use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AssignTask, AttachmentLink, AttachmentLinkStatus, AttachmentSet, AttachmentSetPage,
    BindAttachment, CompleteAttachmentUpload, CostAllocation, CostAllocationPage, CostSource,
    CostSourcePage, CreateAttachmentSet, CreateCost, CreateCostReceipt, CreateMilestone,
    CreateProjectTask, CreateProjectTaskReceipt, CreateReceipt, DecideCost, DecideCostReceipt, DecideHandoff,
    DecideReceipt, DecideWorkLog, DelegateProjectTask,
    GraphActual, GraphPackage,
    GraphTask, HandoffPage, HandoffView, LinkActual, MemberPage, Milestone, MilestonePage,
    MilestonePlacement, PlacementPreview, PrepareHandoff, PrepareWorker, Project, ProjectAccess,
    ProjectGraph,
    ProjectMember, ProjectPage, ProjectTask, ProjectTaskApprovalStep, ProjectTaskDetail,
    ProjectTaskPage, ProjectTaskReceipt, ProjectsError,
    TaskCreationDepartmentOption, TaskCreationLevelOption, TaskCreationOptions,
    TaskCreationPersonOption, TaskCreationWorkspace,
    ProjectsPort, ReserveAttachmentFile, ReserveReceipt, ReviseMilestone, ReviseProjectTask, ReviseReceipt,
    RevokeProjectTaskDelegation, SaveProject, SaveReceipt, SaveWorkLog, StructureReceipt,
    TransitionMilestone, TransitionReceipt,
    TransitionProjectTask, UnassignTask, UpdateProjectTask, UploadStatus, Wbs, WorkLog,
    WorkLogPage, WorkerAccount,
    WorkerAccountsPage, WorkerPeoplePage, WorkerPersonOption, WorkerPlacement, WorkerProfile,
    WorkerSelection, WorkerStartupView, amount_minor_of, js_trim, save_command_key, stamp_guard, transition_next_state,
};

const CSS: &str = include_str!("projects.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
const FORBIDDEN_TEXT: &str = "This area is not open to your access.";
const EDIT_LOCKED_TEXT: &str = "Only the project owner can edit this project.";
const MILESTONE_LOCKED_TEXT: &str = "Only the project owner can change milestones.";
const STRUCTURE_LOCKED_TEXT: &str = "Only the project owner can assign or unassign tasks here.";
const HANDOFF_LOCKED_TEXT: &str = "Only the project owner can prepare a handoff.";
const DOCUMENT_LOCKED_TEXT: &str = "Only the project owner can stage or bind project files.";
const TIME_LOCKED_TEXT: &str = "Only a project member can log time on this project.";
const COST_LOCKED_TEXT: &str = "Cost actuals need the finance read permission.";
const SOURCE_LOCKED_TEXT: &str = "Posted expense lines need the finance read permission.";
const TASK_LOCKED_TEXT: &str = "Only a project member can create tasks on this project.";
const WORKER_LOCKED_TEXT: &str = "Worker preparation needs Company-HR authority.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a ProjectsError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, ProjectsError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn day_text(millis: i64) -> String {
    if millis <= 0 {
        return "—".to_owned();
    }
    let days = millis.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn error_line(error: &ProjectsError) -> String {
    match error {
        ProjectsError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        ProjectsError::Forbidden(message) => {
            if message.is_empty() {
                FORBIDDEN_TEXT.to_owned()
            } else {
                message.clone()
            }
        }
        ProjectsError::NotFound => "That record was not found.".to_owned(),
        ProjectsError::Conflict(message) => message.clone(),
        ProjectsError::Unavailable(message) => message.clone(),
        ProjectsError::Invalid(message) => message.clone(),
    }
}

pub fn access_write(value: Option<&Result<ProjectAccess, ProjectsError>>) -> Option<bool> {
    match value {
        Some(Ok(access)) => Some(access.can_write),
        _ => None,
    }
}

pub fn write_denied(can_write: Option<bool>) -> bool {
    can_write == Some(false)
}

pub fn owner_write_visible(value: Option<&Result<ProjectAccess, ProjectsError>>) -> bool {
    !write_denied(access_write(value))
}

pub fn revoked_access<T>(value: Option<&Result<T, ProjectsError>>) -> bool {
    list_denied(value)
}

pub fn list_denied<T>(value: Option<&Result<T, ProjectsError>>) -> bool {
    matches!(
        value,
        Some(Err(ProjectsError::Forbidden(_))) | Some(Err(ProjectsError::NotFound))
    )
}

pub fn section_fail_visible<T>(value: Option<&Result<T, ProjectsError>>) -> bool {
    matches!(value, Some(Err(_))) && !list_denied(value)
}

pub fn task_create_denied<T>(members: Option<&Result<T, ProjectsError>>) -> bool {
    list_denied(members)
}

pub fn tasks_visible(
    project_id: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
    list: Option<&Result<ProjectTaskPage, ProjectsError>>,
) -> bool {
    if project_id.is_empty() || list_denied(list) {
        return false;
    }
    if !matches!(record, Some(Ok(Some(project))) if project.id == project_id) {
        return false;
    }
    match list {
        Some(Ok(page)) => page
            .items
            .iter()
            .all(|task| task.project_id.as_deref() == Some(project_id)),
        _ => false,
    }
}

pub fn task_create_allowed(
    workspace: Option<&Result<TaskCreationWorkspace, ProjectsError>>,
) -> bool {
    matches!(workspace, Some(Ok(found)) if found.can_create)
}

pub fn task_workspace_visible(
    project_id: &str,
    workspace: Option<&Result<TaskCreationWorkspace, ProjectsError>>,
) -> bool {
    !project_id.is_empty()
        && matches!(workspace, Some(Ok(found)) if found.project.id == project_id)
}

pub fn task_create_denied_reason(
    workspace: Option<&Result<TaskCreationWorkspace, ProjectsError>>,
) -> Option<String> {
    match workspace {
        Some(Ok(found)) if !found.can_create => Some(
            found
                .reason
                .clone()
                .unwrap_or_else(|| TASK_LOCKED_TEXT.to_owned()),
        ),
        _ => None,
    }
}

pub fn task_new_due_seed(initial: Option<&str>) -> String {
    match initial {
        Some(value) if due_iso(js_trim(value)).is_some() => js_trim(value).to_owned(),
        _ => String::new(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssigneeOption {
    pub user_id: String,
    pub label: String,
}

pub fn assignee_label(
    person: &TaskCreationPersonOption,
    departments: &[TaskCreationDepartmentOption],
    levels: &[TaskCreationLevelOption],
) -> String {
    let name = js_trim(&person.legal_name);
    let name = if name.is_empty() {
        person.user_id.as_str()
    } else {
        name
    };
    let department = person
        .department_id
        .as_deref()
        .map(|id| {
            departments
                .iter()
                .find(|found| found.id == id)
                .map(|found| found.display_name.as_str())
                .unwrap_or(id)
        })
        .unwrap_or("");
    let level = match person.level_name.as_deref().map(js_trim) {
        Some(found) if !found.is_empty() => found,
        _ => person
            .level_id
            .as_deref()
            .map(|id| {
                levels
                    .iter()
                    .find(|found| found.id == id)
                    .map(|found| found.name.as_str())
                    .unwrap_or(id)
            })
            .unwrap_or(""),
    };
    join_bits(&[name, department, level])
}

pub fn assignee_options(options: &TaskCreationOptions) -> Vec<AssigneeOption> {
    let mut out: Vec<AssigneeOption> = Vec::new();
    for person in &options.people {
        if person.user_id.is_empty() || out.iter().any(|seen| seen.user_id == person.user_id) {
            continue;
        }
        out.push(AssigneeOption {
            user_id: person.user_id.clone(),
            label: assignee_label(person, &options.departments, &options.levels),
        });
    }
    out
}

pub fn project_assignee_options(
    options: &TaskCreationOptions,
    owner_id: Option<&str>,
    members: &[String],
    roster_ready: bool,
) -> Vec<AssigneeOption> {
    if !roster_ready {
        return Vec::new();
    }
    let eligible = owner_options(owner_id, members);
    assignee_options(options)
        .into_iter()
        .filter(|option| eligible.iter().any(|seen| seen == &option.user_id))
        .collect()
}

pub fn assignee_ids(options: &[AssigneeOption]) -> Vec<String> {
    options
        .iter()
        .map(|option| option.user_id.clone())
        .collect()
}

pub fn assignee_allowed(options: &[AssigneeOption], user_id: &str) -> bool {
    options.iter().any(|option| option.user_id == user_id)
}

pub fn assignee_seed(options: &[AssigneeOption], preferred: Option<&str>) -> String {
    match preferred {
        Some(found) if assignee_allowed(options, found) => found.to_owned(),
        _ => options
            .first()
            .map(|option| option.user_id.clone())
            .unwrap_or_default(),
    }
}

pub const EDIT_ASSIGNEE_PLACEHOLDER: &str = "Choose an assignee from the available staff.";

pub fn edit_assignee_seed(options: &[String], current: &str) -> String {
    if !current.is_empty() && options.iter().any(|seen| seen == current) {
        current.to_owned()
    } else {
        String::new()
    }
}

pub fn edit_assignee_chosen(options: &[String], selected: &str) -> bool {
    !selected.is_empty() && options.iter().any(|seen| seen == selected)
}

pub fn project_record_visible(
    project_id: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
) -> bool {
    !project_id.is_empty()
        && matches!(record, Some(Ok(Some(project))) if project.id == project_id)
}

pub fn detail_scope_changed(seen_stamp: &str, prop_stamp: &str) -> bool {
    seen_stamp != prop_stamp
}

pub fn detail_reload_version_ok(
    expected: Option<&(String, i64, String)>,
    project: &Project,
    stamp: &str,
) -> bool {
    match expected {
        Some((id, version, expected_stamp)) => {
            id == &project.id && expected_stamp == stamp && project.version == *version
        }
        None => true,
    }
}

pub fn detail_reload_bind_ok(bind_stamp: &str, now_stamp: &str) -> bool {
    bind_stamp == now_stamp
}

pub fn record_href(
    holding_slug: &str,
    project_id: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
) -> Option<String> {
    if !project_record_visible(project_id, record) {
        return None;
    }
    project_link(holding_slug, project_id).map(|link| project_href(&link))
}

pub fn wbs_href(
    holding_slug: &str,
    project_id: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
) -> Option<String> {
    if !project_record_visible(project_id, record) {
        return None;
    }
    project_link(holding_slug, project_id).map(|link| format!("{}/wbs", project_href(&link)))
}

pub fn milestones_visible(
    project_id: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
    list: Option<&Result<MilestonePage, ProjectsError>>,
) -> bool {
    if project_id.is_empty() || list_denied(list) {
        return false;
    }
    if !matches!(record, Some(Ok(Some(project))) if project.id == project_id) {
        return false;
    }
    match list {
        Some(Ok(page)) => page
            .items
            .iter()
            .all(|milestone| milestone.project_id == project_id),
        _ => false,
    }
}

pub fn wbs_visible(
    project_id: &str,
    value: Option<&Result<Option<Wbs>, ProjectsError>>,
) -> bool {
    if project_id.is_empty() {
        return false;
    }
    let Some(Ok(Some(wbs))) = value else {
        return false;
    };
    if wbs.project.id != project_id || wbs.milestones.len() > 1000 {
        return false;
    }
    wbs.milestones.iter().all(|milestone| {
        !milestone.id.is_empty()
            && milestone.project_id == project_id
            && wbs
                .milestones
                .iter()
                .filter(|found| found.id == milestone.id)
                .count()
                == 1
            && milestone
                .depends_on
                .iter()
                .all(|title| {
                    wbs.milestones
                        .iter()
                        .any(|found| found.id != milestone.id && &found.title == title)
                })
            && milestone
                .blocked_by
                .iter()
                .all(|title| milestone.depends_on.iter().any(|found| found == title))
    })
}

pub fn handoffs_visible(
    project_id: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
    list: Option<&Result<HandoffPage, ProjectsError>>,
) -> bool {
    if project_id.is_empty() || list_denied(list) {
        return false;
    }
    if !matches!(record, Some(Ok(Some(project))) if project.id == project_id) {
        return false;
    }
    match list {
        Some(Ok(page)) => page
            .items
            .iter()
            .all(|handoff| handoff.project_id == project_id),
        _ => false,
    }
}

pub fn attachments_visible(
    project_id: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
    list: Option<&Result<AttachmentSetPage, ProjectsError>>,
) -> bool {
    if project_id.is_empty() || list_denied(list) {
        return false;
    }
    if !matches!(record, Some(Ok(Some(project))) if project.id == project_id) {
        return false;
    }
    match list {
        Some(Ok(page)) => page
            .items
            .iter()
            .all(|set| set.target_type == "project" && set.target_id == project_id),
        _ => false,
    }
}

pub fn work_logs_visible(
    project_id: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
    list: Option<&Result<WorkLogPage, ProjectsError>>,
) -> bool {
    if project_id.is_empty() || list_denied(list) {
        return false;
    }
    if !matches!(record, Some(Ok(Some(project))) if project.id == project_id) {
        return false;
    }
    match list {
        Some(Ok(page)) => page
            .items
            .iter()
            .all(|log| log.project_id == project_id),
        _ => false,
    }
}

pub fn cost_allocations_visible(
    project_id: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
    list: Option<&Result<CostAllocationPage, ProjectsError>>,
) -> bool {
    if project_id.is_empty() || list_denied(list) {
        return false;
    }
    if !matches!(record, Some(Ok(Some(project))) if project.id == project_id) {
        return false;
    }
    match list {
        Some(Ok(page)) => page
            .items
            .iter()
            .all(|alloc| alloc.project_id == project_id),
        _ => false,
    }
}

pub fn cost_sources_visible(
    project_id: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
    list: Option<&Result<CostSourcePage, ProjectsError>>,
) -> bool {
    if project_id.is_empty() || list_denied(list) {
        return false;
    }
    if !matches!(record, Some(Ok(Some(project))) if project.id == project_id) {
        return false;
    }
    matches!(list, Some(Ok(_)))
}

pub fn owner_locked_visible(
    access: Option<&Result<ProjectAccess, ProjectsError>>,
    record: Option<&Result<Option<Project>, ProjectsError>>,
) -> bool {
    access.is_some()
        && record.is_some()
        && (write_denied(access_write(access)) || list_denied(record))
}

pub fn handoff_locked_visible(
    access: Option<&Result<ProjectAccess, ProjectsError>>,
    members: Option<&Result<MemberPage, ProjectsError>>,
    record: Option<&Result<Option<Project>, ProjectsError>>,
) -> bool {
    access.is_some()
        && members.is_some()
        && record.is_some()
        && (write_denied(access_write(access))
            || list_denied(members)
            || list_denied(record))
}

pub fn worker_denied<T>(value: Option<&Result<T, ProjectsError>>) -> bool {
    list_denied(value)
}

pub fn worker_searches_visible(
    value: Option<&Result<WorkerStartupView, ProjectsError>>,
) -> bool {
    matches!(value, Some(Ok(view)) if view.available)
}

pub fn worker_view_matches(
    view: &WorkerStartupView,
    account_id: Option<&str>,
    person_id: Option<&str>,
) -> bool {
    if let Some(person_id) = person_id {
        match &view.person {
            Some(found) if found.id == person_id => {}
            Some(_) => return false,
            None
                if matches!(
                    view.readiness.as_str(),
                    "account-required"
                        | "schema-required"
                        | "person-required"
                        | "authority-required"
                        | "purchase-required"
                ) => {}
            None => return false,
        }
    }
    if let Some(account_id) = account_id {
        match &view.account {
            Some(found) if found.id == account_id => {}
            Some(_) => return false,
            None
                if matches!(
                    view.readiness.as_str(),
                    "account-required" | "authority-required" | "purchase-required"
                ) => {}
            None => return false,
        }
    }
    true
}

pub fn worker_mismatch_error() -> ProjectsError {
    ProjectsError::Unavailable("malformed worker startup row in projects response".to_owned())
}

pub fn project_edit_denied(
    can_write: Option<bool>,
    members: Option<&Result<MemberPage, ProjectsError>>,
    record: Option<&Result<Option<Project>, ProjectsError>>,
) -> bool {
    write_denied(can_write) || list_denied(members) || list_denied(record)
}

pub fn access_owner(value: Option<&Result<ProjectAccess, ProjectsError>>) -> Option<bool> {
    match value {
        Some(Ok(access)) => Some(access.is_owner),
        _ => None,
    }
}

pub fn retryable(error: &ProjectsError) -> bool {
    matches!(
        error,
        ProjectsError::Unauthorized | ProjectsError::Conflict(_) | ProjectsError::Unavailable(_)
    )
}

pub fn outcome_unknown(error: &ProjectsError) -> bool {
    matches!(error, ProjectsError::Unavailable(_))
}

pub fn submit_held(held: bool) -> bool {
    held
}

pub fn held_after(held: bool, error: Option<&ProjectsError>) -> bool {
    held && !matches!(
        error,
        Some(ProjectsError::Invalid(_))
            | Some(ProjectsError::Forbidden(_))
            | Some(ProjectsError::NotFound)
    )
}

pub fn held_stale(held_stamp: Option<String>, now: &str) -> bool {
    held_stamp.as_deref().is_some_and(|stamp| stamp != now)
}

pub fn receipt_mismatch_error() -> ProjectsError {
    ProjectsError::Invalid(
        "Project save receipt mismatch. Reload and check the current state.".to_owned(),
    )
}

pub fn create_clears_on_reload(has_receipt: bool) -> bool {
    has_receipt
}

pub fn project_row(project: &Project) -> Row {
    Row {
        id: project.id.clone(),
        title: project.title.clone(),
        sub: join_bits(&[&project.state, &project.owner]),
    }
}

pub fn milestone_row(milestone: &Milestone) -> Row {
    Row {
        id: milestone.id.clone(),
        title: milestone.title.clone(),
        sub: join_bits(&[
            &milestone.state,
            &milestone.owner,
            &day_text(milestone.due_at),
        ]),
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn member_row(member: &ProjectMember) -> Row {
    Row {
        id: member.user_id.clone(),
        title: member.user_id.clone(),
        sub: "Member".to_owned(),
    }
}

pub fn project_rows(page: &ProjectPage) -> Vec<Row> {
    page.items.iter().map(project_row).collect()
}

pub fn member_rows(page: &MemberPage) -> Vec<Row> {
    page.items.iter().map(member_row).collect()
}

pub fn milestone_rows(page: &MilestonePage) -> Vec<Row> {
    page.items.iter().map(milestone_row).collect()
}

pub fn find_project<'a>(page: &'a ProjectPage, id: &str) -> Option<&'a Project> {
    page.items.iter().find(|project| project.id == id)
}

pub fn find_milestone<'a>(page: &'a MilestonePage, id: &str) -> Option<&'a Milestone> {
    page.items.iter().find(|milestone| milestone.id == id)
}

pub fn find_member<'a>(page: &'a MemberPage, id: &str) -> Option<&'a ProjectMember> {
    page.items.iter().find(|member| member.user_id == id)
}

pub fn first_project_id(page: &ProjectPage) -> Option<String> {
    page.items.first().map(|project| project.id.clone())
}

pub fn home_project_id(created: Option<&str>, page: &ProjectPage) -> Option<String> {
    match created {
        Some(id)
            if !id.is_empty()
                && id != "."
                && id != ".."
                && !id.chars().any(char::is_control) =>
        {
            Some(id.to_owned())
        }
        _ => first_project_id(page),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_project(page: &ProjectPage, id: &str) -> Pick {
    match find_project(page, id) {
        Some(project) => Pick::Show(project.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_milestone(page: &MilestonePage, id: &str) -> Pick {
    match find_milestone(page, id) {
        Some(milestone) => Pick::Show(milestone.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_member(page: &MemberPage, id: &str) -> Pick {
    match find_member(page, id) {
        Some(member) => Pick::Show(member.user_id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectLink {
    pub slug: String,
    pub id: String,
}

pub fn project_link(slug: &str, id: &str) -> Option<ProjectLink> {
    if slug.is_empty()
        || slug == "."
        || slug == ".."
        || slug.contains('/')
        || slug.chars().any(char::is_control)
    {
        return None;
    }
    if id.is_empty() || id == "." || id == ".." || id.chars().any(char::is_control) {
        return None;
    }
    Some(ProjectLink {
        slug: slug.to_owned(),
        id: id.to_owned(),
    })
}

pub fn project_href(link: &ProjectLink) -> String {
    format!(
        "/holdings/{}/projects-routines/projects/{}",
        erpx_client::wire::escape(&link.slug),
        erpx_client::wire::escape(&link.id)
    )
}

fn unescape(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let digit = |byte: u8| -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    };
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hi = digit(*bytes.get(index + 1)?)?;
            let lo = digit(*bytes.get(index + 2)?)?;
            out.push(hi * 16 + lo);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub fn project_link_of(href: &str) -> Option<ProjectLink> {
    if href.contains('?') || href.contains('#') {
        return None;
    }
    let parts: Vec<&str> = href.split('/').collect();
    if parts.len() != 6
        || parts[0] != ""
        || parts[1] != "holdings"
        || parts[3] != "projects-routines"
        || parts[4] != "projects"
    {
        return None;
    }
    project_link(&unescape(parts[2])?, &unescape(parts[5])?)
}

pub const RECORD_UNAVAILABLE_TEXT: &str =
    "This record is unavailable in your current work scope.";

pub fn record_sections() -> [&'static str; 6] {
    [
        "overview",
        "tasks",
        "structure",
        "actuals",
        "handoff",
        "documents",
    ]
}

pub fn default_record_section() -> &'static str {
    "overview"
}

pub fn record_section_of(raw: &str) -> Option<&'static str> {
    if raw.is_empty() {
        return Some(default_record_section());
    }
    record_sections().into_iter().find(|section| *section == raw)
}

pub fn pick_record_section(raw: &str) -> Pick {
    match record_section_of(raw) {
        Some(section) => Pick::Show(section.to_owned()),
        None => Pick::Missing(raw.to_owned()),
    }
}

pub fn record_denied(error: &ProjectsError) -> bool {
    matches!(
        error,
        ProjectsError::Forbidden(_) | ProjectsError::NotFound
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectRecordLink {
    pub slug: String,
    pub id: String,
    pub section: &'static str,
}

pub fn project_record_link(slug: &str, id: &str, section: &str) -> Option<ProjectRecordLink> {
    let link = project_link(slug, id)?;
    let section = record_section_of(section)?;
    Some(ProjectRecordLink {
        slug: link.slug,
        id: link.id,
        section,
    })
}

pub fn record_link_href(link: &ProjectRecordLink) -> String {
    format!(
        "{}/{}",
        project_href(&ProjectLink {
            slug: link.slug.clone(),
            id: link.id.clone(),
        }),
        erpx_client::wire::escape(link.section)
    )
}

fn record_section_query(query: Option<&str>) -> Option<Option<&'static str>> {
    let Some(query) = query else {
        return Some(None);
    };
    let mut section = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if unescape(key)? != "recordSection" {
            continue;
        }
        if section.is_some() || value.is_empty() {
            return None;
        }
        let value = unescape(value)?;
        section = Some(if value == "wbs" {
            "structure"
        } else {
            record_section_of(&value)?
        });
    }
    Some(section)
}

pub fn record_link_of(href: &str) -> Option<ProjectRecordLink> {
    let bare = href.split('#').next().unwrap_or_default();
    let (path, query) = match bare.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (bare, None),
    };
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 6 && parts.len() != 7 {
        return None;
    }
    if parts[0] != ""
        || parts[1] != "holdings"
        || parts[3] != "projects-routines"
        || parts[4] != "projects"
    {
        return None;
    }
    let path_section = if parts.len() == 6 {
        None
    } else {
        if parts[6].is_empty() {
            return None;
        }
        let segment = unescape(parts[6])?;
        if segment == "wbs" {
            Some("structure")
        } else {
            Some(record_section_of(&segment)?)
        }
    };
    let query_section = record_section_query(query)?;
    if let (Some(path_section), Some(query_section)) = (path_section, query_section) {
        if path_section != query_section {
            return None;
        }
    }
    let section = path_section
        .or(query_section)
        .unwrap_or_else(default_record_section);
    let link = project_link(&unescape(parts[2])?, &unescape(parts[5])?)?;
    Some(ProjectRecordLink {
        slug: link.slug,
        id: link.id,
        section,
    })
}

pub fn record_section_href(
    slug: &str,
    project_id: &str,
    section: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
) -> Option<String> {
    let link = project_record_link(slug, project_id, section)?;
    if !project_record_visible(project_id, record) {
        return None;
    }
    Some(record_link_href(&link))
}

pub fn task_new_back_href(
    slug: &str,
    project_id: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
) -> Option<String> {
    if record.is_none() {
        return None;
    }
    record_section_href(slug, project_id, "tasks", record).or_else(|| projects_root_href(slug))
}

pub fn project_record_back_href(
    slug: &str,
    record: Option<&Result<Option<Project>, ProjectsError>>,
) -> Option<String> {
    if record.is_none() {
        return None;
    }
    projects_root_href(slug)
}

pub const ROOT_UNAVAILABLE_TEXT: &str =
    "This area is unavailable in your current work scope.";

pub fn root_denied<T>(value: Option<&Result<T, ProjectsError>>) -> bool {
    list_denied(value)
}

pub fn root_visible<T>(value: Option<&Result<T, ProjectsError>>) -> bool {
    matches!(value, Some(Ok(_)))
}

pub fn projects_root_href(slug: &str) -> Option<String> {
    if slug.is_empty()
        || slug == "."
        || slug == ".."
        || slug.contains('/')
        || slug.chars().any(char::is_control)
    {
        return None;
    }
    Some(format!(
        "/holdings/{}/projects-routines/projects",
        erpx_client::wire::escape(slug)
    ))
}

pub fn projects_root_of(href: &str) -> Option<String> {
    if href.contains('?') || href.contains('#') {
        return None;
    }
    let parts: Vec<&str> = href.split('/').collect();
    let shape_ok = match parts.len() {
        4 => parts[3] == "projects-routines",
        5 => parts[3] == "projects-routines" && parts[4] == "projects",
        _ => false,
    };
    if !shape_ok || parts[0] != "" || parts[1] != "holdings" {
        return None;
    }
    let slug = unescape(parts[2])?;
    projects_root_href(&slug)?;
    Some(slug)
}

pub fn root_entry_href(
    slug: &str,
    value: Option<&Result<ProjectPage, ProjectsError>>,
) -> Option<String> {
    if !root_visible(value) {
        return None;
    }
    projects_root_href(slug)
}

pub fn worker_prepare_href(
    slug: &str,
    value: Option<&Result<WorkerStartupView, ProjectsError>>,
) -> Option<String> {
    match value {
        Some(Ok(view)) if view.available && view.can_prepare => {
            projects_root_href(slug).map(|root| format!("{root}/settings/workers"))
        }
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootGate<'a> {
    Fail(&'a ProjectsError),
    Unavailable,
    Show,
}

pub fn root_gate<'a, T>(slug: &str, value: Option<&'a Result<T, ProjectsError>>) -> RootGate<'a> {
    if let Some(Err(error)) = value {
        if !root_denied(value) {
            return RootGate::Fail(error);
        }
    }
    if projects_root_href(slug).is_none() || root_denied(value) {
        return RootGate::Unavailable;
    }
    RootGate::Show
}

pub fn root_unavailable_error<'a, T>(
    value: Option<&'a Result<T, ProjectsError>>,
) -> Option<&'a ProjectsError> {
    match value {
        Some(Err(error)) if root_denied(value) => Some(error),
        _ => None,
    }
}

pub const WORK_ROLE_CHANGED_TEXT: &str =
    "Your access or selected role changed. Review the current choices and choose again.";
pub const WORK_ROLE_NONE_TEXT: &str =
    "No current role and package can open this page. Return to Apps to choose a workspace.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleOption {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub label: String,
    pub purchase_purpose: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleChoices {
    pub company_id: String,
    pub company_name: String,
    pub revision: i64,
    pub selected_id: Option<String>,
    pub target: Option<String>,
    pub options: Vec<WorkRoleOption>,
}

fn work_role_id_ok(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 128
}

pub fn work_role_visible(choices: &WorkRoleChoices, company_id: &str) -> Vec<WorkRoleOption> {
    if !work_role_id_ok(company_id) || choices.company_id != company_id || choices.revision < 0 {
        return Vec::new();
    }
    choices
        .options
        .iter()
        .filter(|option| {
            work_role_id_ok(&option.assignment_id)
                && option.assignment_version > 0
                && !js_trim(&option.label).is_empty()
        })
        .cloned()
        .collect()
}

pub fn work_role_none_visible(
    value: Option<&Result<WorkRoleChoices, ProjectsError>>,
    company_id: &str,
) -> bool {
    match value {
        Some(Ok(choices)) => work_role_visible(choices, company_id).is_empty(),
        _ => list_denied(value),
    }
}

pub fn work_role_launch_path(company_id: &str, target: &str) -> String {
    format!(
        "/launch?companyId={}&next={}",
        erpx_client::wire::escape(company_id),
        erpx_client::wire::escape(target)
    )
}

pub fn work_role_choose_path(company_id: &str, target: &str, access_changed: bool) -> String {
    let base = format!(
        "/choose-work-role?companyId={}&next={}",
        erpx_client::wire::escape(company_id),
        erpx_client::wire::escape(target)
    );
    if access_changed {
        format!("{base}&notice=access-changed")
    } else {
        base
    }
}

pub fn work_role_auto_launch(
    choices: &WorkRoleChoices,
    notice: Option<&str>,
) -> Option<String> {
    if notice == Some("access-changed") {
        return None;
    }
    let target = choices.target.as_deref()?;
    if target.is_empty() || !work_role_id_ok(&choices.company_id) {
        return None;
    }
    Some(work_role_launch_path(&choices.company_id, target))
}

pub fn work_role_launch_action(holding_routing: bool) -> &'static str {
    if holding_routing {
        "/launch?app=projects"
    } else {
        "/launch"
    }
}

pub fn work_role_pick_valid(
    choices: &WorkRoleChoices,
    company_id: &str,
    assignment_id: &str,
    assignment_version: i64,
    revision: i64,
) -> bool {
    revision == choices.revision
        && work_role_visible(choices, company_id).iter().any(|option| {
            option.assignment_id == assignment_id
                && option.assignment_version == assignment_version
        })
}

pub fn work_role_choice_ok(
    company_id: &str,
    target: &str,
    assignment_id: &str,
    assignment_version: i64,
    revision: i64,
) -> bool {
    work_role_id_ok(company_id)
        && !target.is_empty()
        && target.chars().count() <= 2000
        && work_role_id_ok(assignment_id)
        && assignment_version > 0
        && revision >= 0
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    Show(Project),
    Missing(String),
    Denied(ProjectsError),
}

pub async fn open_project(port: &dyn ProjectsPort, link: &ProjectLink) -> Opened {
    match port.get_project(&link.id).await {
        Ok(Some(project)) if project.id == link.id => Opened::Show(project),
        Ok(Some(_)) => Opened::Denied(ProjectsError::Unavailable(
            "malformed project row in projects response".to_owned(),
        )),
        Ok(None) => Opened::Missing(link.id.clone()),
        Err(error) => Opened::Denied(error),
    }
}

async fn open_record(
    port: &dyn ProjectsPort,
    link: &ProjectLink,
) -> Result<Option<Project>, ProjectsError> {
    match port.get_project(&link.id).await {
        Ok(Some(project)) if project.id == link.id => Ok(Some(project)),
        Ok(_) => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn work_log_row(log: &WorkLog) -> Row {
    Row {
        id: log.id.clone(),
        title: log.work_date.clone(),
        sub: join_bits(&[&log.state, &log.user_id, &format!("{} min", log.minutes)]),
    }
}

pub fn cost_row(alloc: &CostAllocation) -> Row {
    let amount = join_bits(&[&alloc.amount, &alloc.currency]);
    Row {
        id: alloc.id.clone(),
        title: if amount.is_empty() {
            alloc.journal_number.clone()
        } else {
            amount
        },
        sub: join_bits(&[&alloc.state, &alloc.journal_number, &alloc.entry_date]),
    }
}

pub fn work_log_rows(page: &WorkLogPage) -> Vec<Row> {
    page.items.iter().map(work_log_row).collect()
}

pub fn cost_rows(page: &CostAllocationPage) -> Vec<Row> {
    page.items.iter().map(cost_row).collect()
}

pub fn find_work_log<'a>(page: &'a WorkLogPage, id: &str) -> Option<&'a WorkLog> {
    page.items.iter().find(|log| log.id == id)
}

pub fn find_cost<'a>(page: &'a CostAllocationPage, id: &str) -> Option<&'a CostAllocation> {
    page.items.iter().find(|alloc| alloc.id == id)
}

pub fn pick_work_log(page: &WorkLogPage, id: &str) -> Pick {
    match find_work_log(page, id) {
        Some(log) => Pick::Show(log.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_cost(page: &CostAllocationPage, id: &str) -> Pick {
    match find_cost(page, id) {
        Some(alloc) => Pick::Show(alloc.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn log_actions(log: &WorkLog) -> Vec<&'static str> {
    if log.can_review && log.state == "submitted" {
        vec!["approve", "reject"]
    } else {
        Vec::new()
    }
}

pub fn log_revisable(log: &WorkLog) -> bool {
    log.is_actor && log.state == "rejected" && log.version >= 1
}

fn minutes_of(text: &str) -> Result<i64, String> {
    let found = js_trim(text);
    let minutes = found
        .parse::<i64>()
        .map_err(|_| "Enter minutes between 1 and 1440.".to_owned())?;
    if !(1..=1440).contains(&minutes) {
        return Err("Enter minutes between 1 and 1440.".to_owned());
    }
    Ok(minutes)
}

fn work_day(date: &str) -> Option<String> {
    due_iso(date).map(|_| date.to_owned())
}

pub fn work_log_key(nonce: &str) -> String {
    format!("proj-time-{nonce}")
}

fn scope_ok(project_id: &str, record_project: &str) -> bool {
    !project_id.is_empty() && record_project == project_id
}

pub fn save_work_log_draft(
    project_id: &str,
    work_date: &str,
    minutes_text: &str,
    key: &str,
) -> Result<SaveWorkLog, String> {
    if project_id.is_empty() {
        return Err("Reload the project and try again.".to_owned());
    }
    let Some(work_date) = work_day(work_date) else {
        return Err("Enter a valid work date.".to_owned());
    };
    let minutes = minutes_of(minutes_text)?;
    let key_len = key.chars().count();
    if !(8..=180).contains(&key_len)
        || key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("Reload the time entries and try again.".to_owned());
    }
    Ok(SaveWorkLog {
        project_id: project_id.to_owned(),
        work_date,
        minutes,
        expected_version: None,
        expected_id: None,
        key: key.to_owned(),
    })
}

pub fn revise_work_log_draft(
    project_id: &str,
    log: &WorkLog,
    minutes_text: &str,
    key: &str,
) -> Result<SaveWorkLog, String> {
    if !scope_ok(project_id, &log.project_id) || !log_revisable(log) {
        return Err("Reload the time entry and try again.".to_owned());
    }
    let minutes = minutes_of(minutes_text)?;
    let key_len = key.chars().count();
    if !(8..=180).contains(&key_len)
        || key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("Reload the time entries and try again.".to_owned());
    }
    Ok(SaveWorkLog {
        project_id: project_id.to_owned(),
        work_date: log.work_date.clone(),
        minutes,
        expected_version: Some(log.version),
        expected_id: Some(log.id.clone()),
        key: key.to_owned(),
    })
}

pub fn own_work_log_for_date<'a>(logs: &'a [WorkLog], work_date: &str) -> Option<&'a WorkLog> {
    let want = work_day(work_date)?;
    logs.iter()
        .find(|log| log.is_actor && log.work_date == want)
}

pub fn work_log_date_blocked(logs: &[WorkLog], work_date: &str) -> bool {
    own_work_log_for_date(logs, work_date).is_some_and(|log| log.state != "rejected")
}

pub fn save_or_revise_work_log_draft(
    project_id: &str,
    logs: &[WorkLog],
    work_date: &str,
    minutes_text: &str,
    key: &str,
) -> Result<(SaveWorkLog, Option<WorkLog>), String> {
    match own_work_log_for_date(logs, work_date) {
        Some(log) if log.state != "rejected" => {
            Err("This project already has a time entry for that date.".to_owned())
        }
        Some(log) => revise_work_log_draft(project_id, log, minutes_text, key)
            .map(|draft| (draft, Some(log.clone()))),
        None => {
            save_work_log_draft(project_id, work_date, minutes_text, key).map(|draft| (draft, None))
        },
    }
}

pub fn decide_key(nonce: &str, expected_version: i64) -> String {
    format!("proj-time-decide-{nonce}-v{expected_version}")
}

pub fn decide_label(action: &str) -> &'static str {
    match action {
        "approve" => "Approve",
        "reject" => "Reject",
        _ => "Decide",
    }
}

pub fn decide_draft(
    project_id: &str,
    log: &WorkLog,
    action: &str,
    reason: &str,
    key: &str,
) -> Result<DecideWorkLog, String> {
    if !scope_ok(project_id, &log.project_id) || log.version < 1 {
        return Err("Reload the time entry and try again.".to_owned());
    }
    if !log_actions(log).iter().any(|seen| *seen == action) {
        return Err("Choose an action available for this time entry.".to_owned());
    }
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    let key_len = key.chars().count();
    if !(8..=180).contains(&key_len)
        || key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("Reload the time entries and try again.".to_owned());
    }
    Ok(DecideWorkLog {
        project_id: project_id.to_owned(),
        log_id: log.id.clone(),
        action: action.to_owned(),
        expected_version: log.version,
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn work_log_totals_line(
    project_id: &str,
    before: &WorkLog,
    receipt: &DecideReceipt,
    log: &WorkLog,
    graph: &ProjectGraph,
) -> Option<String> {
    if project_id.is_empty()
        || receipt.id.is_empty()
        || receipt.state != "approved"
        || before.state != "submitted"
        || before.project_id != project_id
        || log.project_id != project_id
        || log.id != receipt.id
        || before.id != receipt.id
        || log.version != receipt.version
        || before.version.checked_add(1) != Some(receipt.version)
        || log.state != receipt.state
        || log.minutes != before.minutes
        || log.work_date != before.work_date
        || log.user_id != before.user_id
        || graph.totals.approved_minutes < 0
        || !graph_scoped(graph, project_id)
    {
        return None;
    }
    Some(format!(
        "Recorded project totals: {}",
        graph_totals_line(graph)
    ))
}

pub fn work_log_save_readback_line(
    draft: &SaveWorkLog,
    receipt: &crate::port::WorkLogReceipt,
    prior: Option<&WorkLog>,
    page: &WorkLogPage,
) -> Option<String> {
    if draft.project_id.is_empty()
        || receipt.state != "submitted"
        || !(1..=1440).contains(&draft.minutes)
    {
        return None;
    }
    let shape_ok = match (&draft.expected_id, draft.expected_version, prior) {
        (None, None, None) => {
            receipt.id == format!("project-time-{}", draft.key) && receipt.version == 1
        }
        (Some(want_id), Some(want_version), Some(before)) => {
            scope_ok(&draft.project_id, &before.project_id)
                && want_id == &before.id
                && want_version == before.version
                && before.version >= 1
                && before.state == "rejected"
                && before.is_actor
                && draft.work_date == before.work_date
                && receipt.id == *want_id
                && Some(receipt.version) == before.version.checked_add(1)
        }
        _ => false,
    };
    if !shape_ok {
        return None;
    }
    let mut hits = page.items.iter().filter(|seen| seen.id == receipt.id);
    let found = hits.next()?;
    if hits.next().is_some()
        || !scope_ok(&draft.project_id, &found.project_id)
        || found.version != receipt.version
        || found.state != receipt.state
        || found.work_date != draft.work_date
        || found.minutes != draft.minutes
        || !found.is_actor
        || !found.reviewed_by.is_empty()
        || !found.rejection_reason.is_empty()
    {
        return None;
    }
    if let Some(before) = prior {
        if found.user_id != before.user_id {
            return None;
        }
    }
    Some(format!(
        "Recorded time entry for project {project_id}: entry {entry_id} is {state} (version {version}).",
        project_id = draft.project_id,
        entry_id = found.id,
        state = found.state,
        version = found.version,
    ))
}

pub fn cost_actions(alloc: &CostAllocation) -> Vec<&'static str> {
    if alloc.can_review && alloc.state == "draft" {
        vec!["approve", "reject"]
    } else {
        Vec::new()
    }
}

pub fn cost_decide_key(nonce: &str, expected_version: i64) -> String {
    format!("proj-cost-decide-{nonce}-v{expected_version}")
}

pub fn cost_decide_draft(
    project_id: &str,
    alloc: &CostAllocation,
    action: &str,
    reason: &str,
    key: &str,
) -> Result<DecideCost, String> {
    if !scope_ok(project_id, &alloc.project_id) || alloc.version < 1 {
        return Err("Reload the cost allocation and try again.".to_owned());
    }
    if !cost_actions(alloc).iter().any(|seen| *seen == action) {
        return Err("Choose an action available for this cost allocation.".to_owned());
    }
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    let key_len = key.chars().count();
    if !(8..=180).contains(&key_len)
        || key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("Reload the cost allocations and try again.".to_owned());
    }
    Ok(DecideCost {
        project_id: project_id.to_owned(),
        allocation_id: alloc.id.clone(),
        action: action.to_owned(),
        expected_version: alloc.version,
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn cost_source_row(source: &CostSource) -> Row {
    let remaining = join_bits(&[&source.remaining, &source.currency]);
    Row {
        id: source.source_line_id.clone(),
        title: if remaining.is_empty() {
            source.journal_number.clone()
        } else {
            remaining
        },
        sub: join_bits(&[
            &source.journal_number,
            &source.entry_date,
            &source.account_code,
        ]),
    }
}

pub fn cost_source_rows(page: &CostSourcePage) -> Vec<Row> {
    page.items.iter().map(cost_source_row).collect()
}

pub fn find_cost_source<'a>(page: &'a CostSourcePage, id: &str) -> Option<&'a CostSource> {
    page.items.iter().find(|source| source.source_line_id == id)
}

pub fn pick_cost_source(page: &CostSourcePage, id: &str) -> Pick {
    match find_cost_source(page, id) {
        Some(source) => Pick::Show(source.source_line_id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn source_remaining_minor(source: &CostSource) -> Option<i64> {
    let found = &source.remaining_minor;
    if found.is_empty() || !found.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    found.parse::<i64>().ok()
}

pub fn source_allocatable(source: &CostSource) -> bool {
    source_remaining_minor(source).is_some_and(|minor| minor > 0)
}

pub fn cost_revisable(alloc: &CostAllocation) -> bool {
    alloc.is_creator && alloc.state == "rejected" && alloc.version >= 1
}

fn cost_amount_minor(text: &str) -> Result<i64, String> {
    match amount_minor_of(text) {
        Some(minor) if minor > 0 => Ok(minor),
        _ => Err("Enter an amount greater than zero with up to two decimals.".to_owned()),
    }
}

pub fn create_cost_key(nonce: &str) -> String {
    format!("proj-cost-new-{nonce}")
}

pub fn create_cost_draft(
    project_id: &str,
    source: &CostSource,
    amount_text: &str,
    key: &str,
) -> Result<CreateCost, String> {
    if project_id.is_empty() {
        return Err("Reload the project and try again.".to_owned());
    }
    let Some(remaining) = source_remaining_minor(source) else {
        return Err("Reload the posted expense lines and try again.".to_owned());
    };
    if remaining <= 0 {
        return Err("This expense line is fully allocated.".to_owned());
    }
    let amount = cost_amount_minor(amount_text)?;
    if amount > remaining {
        return Err("Enter an amount no greater than the remaining balance.".to_owned());
    }
    let key_len = key.chars().count();
    if !(8..=180).contains(&key_len)
        || key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("Reload the cost allocations and try again.".to_owned());
    }
    Ok(CreateCost {
        project_id: project_id.to_owned(),
        source_line_id: source.source_line_id.clone(),
        amount: js_trim(amount_text).to_owned(),
        expected_version: None,
        expected_id: None,
        key: key.to_owned(),
    })
}

pub fn revise_cost_key(nonce: &str, expected_version: i64) -> String {
    format!("proj-cost-revise-{nonce}-v{expected_version}")
}

fn cost_revise_display_amount(alloc: &CostAllocation) -> Option<String> {
    let minor = amount_minor_of(&alloc.amount).filter(|minor| *minor > 0)?;
    Some(format!("{}.{:02}", minor / 100, minor % 100))
}

pub fn cost_revise_display_line(
    project_id: &str,
    project_version: i64,
    alloc: &CostAllocation,
) -> Option<String> {
    if project_version < 1
        || !scope_ok(project_id, &alloc.project_id)
        || !cost_revisable(alloc)
        || alloc.currency.is_empty()
    {
        return None;
    }
    let amount = cost_revise_display_amount(alloc)?;
    Some(format!(
        "Amount {} {} · Project version {} · Version {} · Only your own rejected allocation can be revised. The server re-checks state, version and the remaining balance.",
        amount, alloc.currency, project_version, alloc.version
    ))
}

pub fn revise_cost_draft(
    project_id: &str,
    alloc: &CostAllocation,
    amount_text: &str,
    key: &str,
) -> Result<CreateCost, String> {
    if !scope_ok(project_id, &alloc.project_id) || !cost_revisable(alloc) {
        return Err("Reload the cost allocation and try again.".to_owned());
    }
    cost_amount_minor(amount_text)?;
    let key_len = key.chars().count();
    if !(8..=180).contains(&key_len)
        || key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("Reload the cost allocations and try again.".to_owned());
    }
    Ok(CreateCost {
        project_id: project_id.to_owned(),
        source_line_id: alloc.journal_line_id.clone(),
        amount: js_trim(amount_text).to_owned(),
        expected_version: Some(alloc.version),
        expected_id: Some(alloc.id.clone()),
        key: key.to_owned(),
    })
}

pub fn cost_decide_readback_line(
    project_id: &str,
    before: &CostAllocation,
    receipt: &DecideCostReceipt,
    found: &CostAllocation,
) -> Option<String> {
    if project_id.is_empty()
        || receipt.id.is_empty()
        || !matches!(receipt.state.as_str(), "approved" | "rejected")
        || before.state != "draft"
        || before.project_id != project_id
        || found.project_id != project_id
        || found.id != receipt.id
        || before.id != receipt.id
        || found.version != receipt.version
        || before.version.checked_add(1) != Some(receipt.version)
        || found.state != receipt.state
        || found.journal_line_id != before.journal_line_id
        || found.amount != before.amount
        || found.currency.is_empty()
        || found.currency != before.currency
        || found.journal_number != before.journal_number
        || found.journal_number.is_empty()
        || found.entry_date != before.entry_date
        || found.journal_status != before.journal_status
        || found.created_by != before.created_by
        || found.created_by.is_empty()
    {
        return None;
    }
    if receipt.state == "approved" {
        if found.journal_status != "posted"
            || found.approved_by.is_empty()
            || found.approved_by == found.created_by
            || !found.rejection_reason.is_empty()
        {
            return None;
        }
    } else if !found.approved_by.is_empty() || found.rejection_reason.is_empty() {
        return None;
    }
    Some(format!(
        "Recorded cost decision for project {project_id}: {} {} {} is {}.",
        found.journal_number, found.currency, found.amount, found.state
    ))
}

pub fn cost_commit_readback_line(
    project_id: &str,
    before: Option<&CostAllocation>,
    source_before: Option<&CostSource>,
    draft: &CreateCost,
    receipt: &CreateCostReceipt,
    alloc: &CostAllocation,
    source_after: Option<&CostSource>,
) -> Option<String> {
    let minor_of = |text: &str| -> Option<i64> {
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            None
        } else {
            text.parse().ok()
        }
    };
    let amount = amount_minor_of(&alloc.amount).filter(|minor| *minor > 0)?;
    if project_id.is_empty()
        || !scope_ok(project_id, &draft.project_id)
        || amount_minor_of(&draft.amount) != Some(amount)
        || receipt.id.is_empty()
        || receipt.id != alloc.id
        || receipt.version != alloc.version
        || receipt.version < 1
        || receipt.state != "draft"
        || alloc.state != "draft"
        || !scope_ok(project_id, &alloc.project_id)
        || alloc.journal_line_id != draft.source_line_id
        || alloc.journal_status != "posted"
        || alloc.currency.is_empty()
        || alloc.journal_number.is_empty()
    {
        return None;
    }
    let shape_ok = match (before, source_before, &draft.expected_id, draft.expected_version) {
        (None, Some(source), None, None) => {
            receipt.version == 1
                && receipt.id == format!("project-cost-{}", draft.key)
                && source.source_line_id == draft.source_line_id
                && alloc.currency == source.currency
        }
        (Some(prior), None, Some(want_id), Some(want_version)) => {
            cost_revisable(prior)
                && scope_ok(project_id, &prior.project_id)
                && prior.id == *want_id
                && prior.version == want_version
                && prior.journal_line_id == draft.source_line_id
                && alloc.currency == prior.currency
                && !alloc.created_by.is_empty()
                && alloc.created_by == prior.created_by
                && receipt.version == want_version.checked_add(1).unwrap_or(-1)
        }
        _ => false,
    };
    if !shape_ok {
        return None;
    }
    match source_after {
        Some(source) => {
            if source.source_line_id != draft.source_line_id
                || source.currency != alloc.currency
                || source.journal_number != alloc.journal_number
            {
                return None;
            }
            let debit = minor_of(&source.debit_minor).filter(|minor| *minor > 0)?;
            let remaining = source_remaining_minor(source)?;
            if remaining > debit
                || amount_minor_of(&source.debit) != Some(debit)
                || amount_minor_of(&source.remaining) != Some(remaining)
                || debit - remaining < amount
            {
                return None;
            }
            if let Some(prior_source) = source_before {
                if prior_source.debit_minor != source.debit_minor
                    || prior_source.currency != source.currency
                    || prior_source.journal_id != source.journal_id
                    || source_remaining_minor(prior_source) != remaining.checked_add(amount)
                {
                    return None;
                }
            }
            Some(format!(
                "Allocation {} is draft (version {}). {} {} committed against {} debit {} {}; remaining {} {}.",
                alloc.id,
                alloc.version,
                alloc.amount,
                alloc.currency,
                source.journal_number,
                source.debit,
                source.currency,
                source.remaining,
                source.currency
            ))
        }
        None => {
            let source = source_before?;
            let debit = minor_of(&source.debit_minor).filter(|minor| *minor > 0)?;
            if alloc.currency != source.currency
                || alloc.journal_number != source.journal_number
                || amount_minor_of(&source.debit) != Some(debit)
                || source_remaining_minor(source) != Some(amount)
            {
                return None;
            }
            Some(format!(
                "Allocation {} is draft (version {}). {} {} committed against {} debit {} {}; remaining 0 {}.",
                alloc.id,
                alloc.version,
                alloc.amount,
                alloc.currency,
                source.journal_number,
                source.debit,
                source.currency,
                source.currency
            ))
        }
    }
}

pub fn handoff_row(handoff: &HandoffView) -> Row {
    Row {
        id: handoff.id.clone(),
        title: handoff.status.clone(),
        sub: join_bits(&[
            &handoff.recipient_id,
            &handoff.prepared_by,
            &day_text(handoff.prepared_at),
        ]),
    }
}

pub fn handoff_rows(page: &HandoffPage) -> Vec<Row> {
    page.items.iter().map(handoff_row).collect()
}

pub fn find_handoff<'a>(page: &'a HandoffPage, id: &str) -> Option<&'a HandoffView> {
    page.items.iter().find(|handoff| handoff.id == id)
}

pub fn pick_handoff(page: &HandoffPage, id: &str) -> Pick {
    match find_handoff(page, id) {
        Some(handoff) => Pick::Show(handoff.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn handoff_actions(handoff: &HandoffView, project_state: Option<&str>) -> Vec<&'static str> {
    match handoff.status.as_str() {
        "pending" if project_state == Some("handoff_pending") && handoff.is_preparer => {
            vec!["cancel-handoff"]
        }
        "pending"
            if project_state == Some("handoff_pending")
                && handoff.is_recipient
                && !handoff.is_preparer =>
        {
            vec!["accept-handoff", "reject-handoff"]
        }
        "accepted"
            if project_state == Some("completed")
                && handoff.is_recipient
                && !handoff.is_project_owner =>
        {
            vec!["reopen"]
        }
        _ => Vec::new(),
    }
}

pub fn handoff_recipient_options(owner_id: Option<&str>, members: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for found in members {
        if Some(found.as_str()) != owner_id
            && !found.is_empty()
            && !out.iter().any(|seen| seen == found)
        {
            out.push(found.clone());
        }
    }
    out
}

pub fn handoff_label(action: &str) -> &'static str {
    match action {
        "accept-handoff" => "Accept",
        "reject-handoff" => "Reject",
        "cancel-handoff" => "Cancel",
        "reopen" => "Reopen",
        "prepare-handoff" => "Prepare",
        _ => "Decide",
    }
}

pub fn prepare_handoff_key(nonce: &str) -> String {
    format!("proj-handoff-{nonce}")
}

pub fn decide_handoff_key(nonce: &str, handoff_version: i64) -> String {
    format!("proj-handoff-decide-{nonce}-v{handoff_version}")
}

fn handoff_key_ok(key: &str) -> bool {
    (8..=180).contains(&key.chars().count())
        && !key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
}

pub fn prepare_handoff_draft(
    project_id: &str,
    expected_version: i64,
    recipient_id: &str,
    evidence: &str,
    reason: &str,
    key: &str,
) -> Result<PrepareHandoff, String> {
    if project_id.is_empty() || expected_version < 1 {
        return Err("Reload the project and try again.".to_owned());
    }
    if recipient_id.is_empty()
        || recipient_id.encode_utf16().count() > 200
        || recipient_id.chars().any(char::is_control)
    {
        return Err("Choose a recipient from the project members.".to_owned());
    }
    let evidence_len = js_trim(evidence).chars().count();
    if !(3..=10_000).contains(&evidence_len) {
        return Err("Enter evidence of 3 to 10000 characters.".to_owned());
    }
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    if !handoff_key_ok(key) {
        return Err("Reload the handoffs and try again.".to_owned());
    }
    Ok(PrepareHandoff {
        project_id: project_id.to_owned(),
        expected_version,
        recipient_id: recipient_id.to_owned(),
        evidence: evidence.to_owned(),
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn handoff_prepare_readback_line(
    project_id: &str,
    owner_id: Option<&str>,
    draft: &PrepareHandoff,
    receipt: &crate::port::HandoffReceipt,
    found: &HandoffView,
    reread_project: Option<&Project>,
) -> Option<String> {
    let owner = owner_id?;
    let want_handoff = format!("project-handoff-{}", draft.key);
    if owner.is_empty()
        || draft.recipient_id.is_empty()
        || draft.recipient_id == owner
        || !scope_ok(project_id, &found.project_id)
        || draft.project_id != project_id
        || receipt.id != project_id
        || found.id != want_handoff
        || receipt.handoff_id != want_handoff
        || receipt.version != draft.expected_version.checked_add(1)?
        || receipt.state != "handoff_pending"
        || receipt.snapshot_sha256 != found.snapshot_sha256
        || found.snapshot_sha256.is_empty()
        || found.status != "pending"
        || found.version != 1
        || found.source_project_version != draft.expected_version
        || found.recipient_id != draft.recipient_id
        || found.prepared_by != owner
        || found.prepared_at < 1
        || js_trim(&found.evidence) != js_trim(&draft.evidence)
        || js_trim(&found.evidence).is_empty()
        || !found.decided_by.is_empty()
        || found.decided_at.is_some()
        || !js_trim(&found.decision_reason).is_empty()
    {
        return None;
    }
    let reread = reread_project?;
    if reread.id != project_id
        || reread.version != receipt.version
        || reread.state != receipt.state
        || reread.owner != owner
    {
        return None;
    }
    Some(format!(
        "Recorded handoff preparation for project {project_id}: handoff {handoff_id} is {status} for {recipient_id}, project is {state} (version {version}).",
        handoff_id = found.id,
        status = found.status,
        recipient_id = found.recipient_id,
        state = receipt.state,
        version = receipt.version,
    ))
}

pub fn decide_handoff_draft(
    project_id: &str,
    expected_version: i64,
    handoff: &HandoffView,
    project_state: Option<&str>,
    action: &str,
    reason: &str,
    key: &str,
) -> Result<DecideHandoff, String> {
    if !scope_ok(project_id, &handoff.project_id) || expected_version < 1 || handoff.version < 1 {
        return Err("Reload the handoffs and try again.".to_owned());
    }
    if !handoff_actions(handoff, project_state)
        .iter()
        .any(|seen| *seen == action)
    {
        return Err("Choose an action available for this handoff.".to_owned());
    }
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    if !handoff_key_ok(key) {
        return Err("Reload the handoffs and try again.".to_owned());
    }
    Ok(DecideHandoff {
        project_id: project_id.to_owned(),
        handoff_id: handoff.id.clone(),
        handoff_version: handoff.version,
        expected_version,
        action: action.to_owned(),
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn handoff_decide_readback_line(
    project_id: &str,
    before: &HandoffView,
    draft: &DecideHandoff,
    receipt: &crate::port::HandoffReceipt,
    found: &HandoffView,
    reread_project: Option<&Project>,
) -> Option<String> {
    let (want_status, want_project_state) = match draft.action.as_str() {
        "accept-handoff" => ("accepted", "completed"),
        "reject-handoff" => ("rejected", "active"),
        "cancel-handoff" => ("cancelled", "active"),
        "reopen" => ("accepted", "active"),
        _ => return None,
    };
    if !scope_ok(project_id, &before.project_id)
        || draft.project_id != project_id
        || found.project_id != project_id
        || receipt.id != project_id
        || draft.handoff_id != before.id
        || found.id != before.id
        || receipt.handoff_id != before.id
        || draft.handoff_version != before.version
        || receipt.version != draft.expected_version.checked_add(1)?
        || receipt.state != want_project_state
        || receipt.snapshot_sha256 != before.snapshot_sha256
        || found.snapshot_sha256 != before.snapshot_sha256
        || found.recipient_id != before.recipient_id
        || found.prepared_by != before.prepared_by
        || found.evidence != before.evidence
        || found.source_project_version != before.source_project_version
        || found.prepared_at != before.prepared_at
    {
        return None;
    }
    let reread = reread_project?;
    if reread.id != project_id || reread.version != receipt.version || reread.state != receipt.state {
        return None;
    }
    if draft.action == "reopen" {
        if before.status != "accepted"
            || found.status != want_status
            || found.version != before.version
            || found.decided_by.is_empty()
            || found.decided_at.is_none()
            || found.decided_by != before.decided_by
            || found.decided_at != before.decided_at
            || found.decision_reason != before.decision_reason
        {
            return None;
        }
    } else {
        if before.status != "pending"
            || found.status != want_status
            || found.version != before.version.checked_add(1)?
            || found.decided_at.is_none()
            || js_trim(&found.decision_reason) != js_trim(&draft.reason)
            || js_trim(&found.decision_reason).is_empty()
        {
            return None;
        }
        let want_decider = if draft.action == "cancel-handoff" {
            &before.prepared_by
        } else {
            &before.recipient_id
        };
        if &found.decided_by != want_decider {
            return None;
        }
    }
    Some(format!(
        "Recorded handoff decision for project {project_id}: handoff {handoff_id} is {status}, project is {state} (version {version}).",
        handoff_id = found.id,
        status = found.status,
        state = receipt.state,
        version = receipt.version,
    ))
}

pub fn project_task_state_label(state: &str) -> &'static str {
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

pub fn project_task_row(task: &ProjectTask) -> Row {
    let due = task.due_at.map(day_text).unwrap_or_default();
    Row {
        id: task.id.clone(),
        title: task.title.clone(),
        sub: join_bits(&[
            project_task_state_label(&task.state),
            &task.assignee_user_id,
            &due,
        ]),
    }
}

pub fn project_task_rows(page: &ProjectTaskPage) -> Vec<Row> {
    page.items.iter().map(project_task_row).collect()
}

pub fn find_project_task<'a>(page: &'a ProjectTaskPage, id: &str) -> Option<&'a ProjectTask> {
    page.items.iter().find(|task| task.id == id)
}

pub fn pick_project_task(page: &ProjectTaskPage, id: &str) -> Pick {
    match find_project_task(page, id) {
        Some(task) => Pick::Show(task.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn create_project_task_key(nonce: &str) -> String {
    format!("proj-task-new-{nonce}")
}

fn approver_ids(text: &str) -> Result<Vec<String>, String> {
    let ids = member_ids(text).map_err(|_| "Review the approver list.".to_owned())?;
    if ids.len() > 20 {
        return Err("Use at most twenty approvers for one task phase.".to_owned());
    }
    Ok(ids)
}

fn task_approver_check(
    assignee_user_id: &str,
    start_approvers: &[String],
    completion_approvers: &[String],
    due_date: &str,
) -> Result<(), String> {
    if start_approvers.iter().chain(completion_approvers.iter()).any(|seen| seen == assignee_user_id) {
        return Err("Approvers cannot include the assignee.".to_owned());
    }
    if (!start_approvers.is_empty() || !completion_approvers.is_empty())
        && js_trim(due_date).is_empty()
    {
        return Err("Set a due date for work that requires approval.".to_owned());
    }
    Ok(())
}

pub fn create_project_task_draft(
    project_id: &str,
    title: &str,
    description: &str,
    assignee_user_id: &str,
    due_date: &str,
    start_text: &str,
    completion_text: &str,
    key: &str,
) -> Result<CreateProjectTask, String> {
    if project_id.is_empty() || project_id.chars().any(char::is_control) || project_id.contains('/')
    {
        return Err("Reload the project and try again.".to_owned());
    }
    let title_len = js_trim(title).chars().count();
    if !(2..=200).contains(&title_len) {
        return Err("Enter a title of 2 to 200 characters.".to_owned());
    }
    if js_trim(description).chars().count() > 10_000 {
        return Err("Review the task details.".to_owned());
    }
    if assignee_user_id.is_empty()
        || assignee_user_id.encode_utf16().count() > 200
        || assignee_user_id.chars().any(char::is_control)
    {
        return Err("Choose an assignee from the project members.".to_owned());
    }
    let due_at = if js_trim(due_date).is_empty() {
        None
    } else {
        Some(due_iso(js_trim(due_date)).ok_or_else(|| "Enter a valid due date.".to_owned())?)
    };
    let start_approvers = approver_ids(start_text)?;
    let completion_approvers = approver_ids(completion_text)?;
    task_approver_check(assignee_user_id, &start_approvers, &completion_approvers, due_date)?;
    let key_len = key.chars().count();
    if !(8..=180).contains(&key_len)
        || key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("Reload the project tasks and try again.".to_owned());
    }
    Ok(CreateProjectTask {
        project_id: project_id.to_owned(),
        title: title.to_owned(),
        description: description.to_owned(),
        assignee_user_id: assignee_user_id.to_owned(),
        due_at,
        start_approvers,
        completion_approvers,
        key: key.to_owned(),
    })
}

pub fn task_approval_visible(detail: &ProjectTaskDetail) -> bool {
    !detail.approval_steps.is_empty()
        || detail.approval_blocked_reason.is_some()
        || !matches!(detail.approval_state.as_str(), "not_required" | "none")
}

pub fn approval_state_line(detail: &ProjectTaskDetail) -> Option<String> {
    if !task_approval_visible(detail) {
        return None;
    }
    match &detail.approval_phase {
        Some(phase) => Some(format!(
            "{} \u{b7} {} approval",
            detail.approval_state, phase
        )),
        None => Some(detail.approval_state.clone()),
    }
}

pub fn approval_step_source(snapshot: Option<&str>) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(snapshot?).ok()?;
    let object = value.as_object()?;
    if let Some(version) = object
        .get("departmentPolicyVersion")
        .and_then(serde_json::Value::as_i64)
    {
        let head = if object
            .get("departmentPolicyId")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|found| !found.is_empty())
        {
            format!("Department flow v{version}")
        } else {
            "Appointed department head".to_owned()
        };
        let kind = object
            .get("selector")
            .and_then(serde_json::Value::as_object)
            .and_then(|selector| selector.get("kind"))
            .and_then(serde_json::Value::as_str);
        let kind = if kind == Some("position") {
            "position"
        } else {
            "person"
        };
        let rerouted = object
            .get("rerouted")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        return Some(if rerouted {
            format!("{head} \u{b7} {kind} \u{b7} approver changed")
        } else {
            format!("{head} \u{b7} {kind}")
        });
    }
    if object.get("appointmentKind").and_then(serde_json::Value::as_str) == Some("hr") {
        let appointed = object
            .get("appointedPersonId")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|found| !found.is_empty());
        return Some(
            if appointed {
                "Appointed HR reviewer".to_owned()
            } else {
                "HR role".to_owned()
            },
        );
    }
    None
}

pub fn approval_step_line(step: &ProjectTaskApprovalStep) -> String {
    let approver = step
        .approver_name
        .as_deref()
        .filter(|found| !found.is_empty())
        .unwrap_or(step.approver_user_id.as_str());
    let kind = if step.authority == "hr_admin" {
        "HR"
    } else if step.stage.as_deref() == Some("department_approval") {
        "Department approver"
    } else {
        "Named approver"
    };
    let mut line = format!("{} \u{b7} {} \u{b7} {}", approver, kind, step.state);
    if let Some(source) = approval_step_source(step.route_snapshot_json.as_deref()) {
        line.push_str(" \u{b7} ");
        line.push_str(&source);
    }
    line
}

pub fn approval_step_decision_line(step: &ProjectTaskApprovalStep) -> Option<String> {
    let decision = step.decision.as_ref()?;
    let label = match decision.action.as_str() {
        "override" => "Decision on behalf of assigned approver",
        "reroute" => "Approver changed",
        action => action,
    };
    let actor = decision
        .actor_name
        .as_deref()
        .filter(|found| !found.is_empty())
        .unwrap_or(decision.actor_user_id.as_str());
    let reason = js_trim(&decision.reason);
    let reason = if reason.is_empty() {
        "No additional note"
    } else {
        reason
    };
    Some(format!(
        "{} by {} at {}: {}",
        label,
        actor,
        day_text(decision.created_at),
        reason
    ))
}

pub fn current_approval_step(detail: &ProjectTaskDetail) -> Option<&ProjectTaskApprovalStep> {
    if detail.approval_state != "pending" {
        return None;
    }
    detail
        .approval_steps
        .iter()
        .filter(|step| step.state == "pending")
        .min_by_key(|step| step.ordinal)
}

pub fn pending_approval_step(detail: &ProjectTaskDetail) -> Option<&ProjectTaskApprovalStep> {
    if !detail.can_decide {
        return None;
    }
    current_approval_step(detail)
}

pub fn pending_approval_actions(detail: &ProjectTaskDetail) -> Vec<&'static str> {
    if pending_approval_step(detail).is_none() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for action in ["approve", "reject"] {
        if detail.permitted_actions.iter().any(|seen| seen == action) {
            out.push(action);
        }
    }
    out
}

pub fn approval_current_line(detail: &ProjectTaskDetail) -> Option<String> {
    if let Some(step) = pending_approval_step(detail) {
        return Some(format!(
            "Your decision is pending: {}",
            approval_step_line(step)
        ));
    }
    current_approval_step(detail).map(|step| format!("Current step: {}", approval_step_line(step)))
}

pub fn approval_readback_line(
    receipt: &ProjectTaskReceipt,
    detail: &ProjectTaskDetail,
) -> Option<String> {
    if receipt.id != detail.task.id
        || receipt.version != detail.task.version
        || receipt.state != detail.task.state
    {
        return None;
    }
    let state_line = approval_state_line(detail)?;
    let mut line = format!("Latest approval: {state_line}");
    if let Some(step) = current_approval_step(detail) {
        line.push_str(" \u{b7} Next: ");
        line.push_str(&approval_step_line(step));
    }
    Some(line)
}

pub fn task_close_readback_line(
    receipt: &ProjectTaskReceipt,
    detail: &ProjectTaskDetail,
    graph: &ProjectGraph,
) -> Option<String> {
    if receipt.id != detail.task.id
        || receipt.version != detail.task.version
        || receipt.state != detail.task.state
        || !matches!(
            receipt.state.as_str(),
            "draft"
                | "start_approval"
                | "ready"
                | "in_progress"
                | "completion_approval"
                | "rework"
                | "completed"
                | "cancelled"
        )
    {
        return None;
    }
    let project_id = detail.task.project_id.as_deref()?;
    if project_id.is_empty() || !graph_scoped(graph, project_id) {
        return None;
    }
    let task = graph.tasks.iter().find(|found| found.id == receipt.id)?;
    if task.version != receipt.version || task.state != receipt.state {
        return None;
    }
    let label = project_task_state_label(&receipt.state);
    match (&task.milestone_id, task.binding_version) {
        (Some(milestone_id), Some(binding_version)) => {
            if binding_version < 1 || milestone_id.is_empty() {
                return None;
            }
            let parent = graph
                .packages
                .iter()
                .find(|package| package.milestone.id == *milestone_id)?;
            if !matches!(
                parent.milestone.state.as_str(),
                "planned" | "in_progress" | "completed" | "cancelled"
            ) {
                return None;
            }
            Some(format!(
                "Task {} persisted as {label} (version {}) under milestone {milestone_id}: {}.",
                receipt.id, receipt.version, parent.milestone.state
            ))
        }
        (None, None) => Some(format!(
            "Task {} persisted as {label} (version {}) with no parent milestone.",
            receipt.id, receipt.version
        )),
        _ => None,
    }
}

pub fn assignee_readback_line(
    task_id: &str,
    version: i64,
    state: &str,
    assignee_user_id: &str,
    detail: &ProjectTaskDetail,
) -> Option<String> {
    if task_id.is_empty()
        || assignee_user_id.is_empty()
        || detail.task.id != task_id
        || detail.task.version != version
        || detail.task.state != state
        || detail.task.assignee_user_id != assignee_user_id
    {
        return None;
    }
    Some(format!("Assignee: {}", detail.task.assignee_user_id))
}

pub fn project_task_detail_row(detail: &ProjectTaskDetail) -> Row {
    let due = detail.task.due_at.map(day_text).unwrap_or_default();
    Row {
        id: detail.task.id.clone(),
        title: detail.task.title.clone(),
        sub: join_bits(&[
            project_task_state_label(&detail.task.state),
            &detail.task.assignee_user_id,
            &due,
        ]),
    }
}

pub fn task_transition_actions(detail: &ProjectTaskDetail) -> Vec<&'static str> {
    const ORDER: [&str; 7] = [
        "submit", "start", "save-progress", "complete", "approve", "reject", "cancel",
    ];
    let mut out = Vec::new();
    for action in ORDER {
        if matches!(action, "approve" | "reject") && pending_approval_step(detail).is_none() {
            continue;
        }
        if detail.permitted_actions.iter().any(|seen| seen == action) {
            out.push(match action {
                "submit" => "submit",
                "start" => "start",
                "save-progress" => "save-progress",
                "complete" => "complete",
                "approve" => "approve",
                "reject" => "reject",
                _ => "cancel",
            });
        }
    }
    out
}

pub fn task_can_update(detail: &ProjectTaskDetail) -> bool {
    detail.permitted_actions.iter().any(|seen| seen == "edit")
}

pub fn task_can_revise(detail: &ProjectTaskDetail) -> bool {
    !task_can_update(detail)
        && detail.permitted_actions.iter().any(|seen| seen == "revise")
        && detail.task.state != "draft"
}

fn task_was_reviewed(detail: &ProjectTaskDetail) -> bool {
    detail.has_start_approvers || detail.has_completion_approvers
}

pub fn task_can_delegate(detail: &ProjectTaskDetail) -> bool {
    detail.permitted_actions.iter().any(|seen| seen == "delegate")
        && detail.active_delegation.is_none()
}

pub fn task_action_label(action: &str) -> &'static str {
    match action {
        "submit" => "Submit",
        "start" => "Start",
        "save-progress" => "Save progress",
        "complete" => "Complete",
        "approve" => "Approve",
        "reject" => "Reject",
        "cancel" => "Cancel",
        _ => "Task action",
    }
}

fn task_key_ok(key: &str) -> bool {
    (8..=180).contains(&key.chars().count())
        && !key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
}

pub fn revise_task_key(nonce: &str, expected_version: i64) -> String {
    format!("proj-task-revise-{nonce}-v{expected_version}")
}

pub fn update_task_key(nonce: &str, expected_version: i64) -> String {
    format!("proj-task-save-{nonce}-v{expected_version}")
}

pub fn transition_task_key(nonce: &str, expected_version: i64) -> String {
    format!("proj-task-move-{nonce}-v{expected_version}")
}

pub fn delegate_task_key(nonce: &str, expected_version: i64) -> String {
    format!("proj-task-delegate-{nonce}-v{expected_version}")
}

pub fn revoke_task_key(nonce: &str, expected_version: i64) -> String {
    format!("proj-task-revoke-{nonce}-v{expected_version}")
}

fn task_save_fields(
    detail: &ProjectTaskDetail,
    title: &str,
    description: &str,
    assignee_user_id: &str,
    due_date: &str,
    start_text: &str,
    completion_text: &str,
) -> Result<(Option<String>, Vec<String>, Vec<String>), String> {
    if detail.task.version < 1 || detail.task.project_id.is_none() {
        return Err("Reload the project task and try again.".to_owned());
    }
    let title_len = js_trim(title).chars().count();
    if !(2..=200).contains(&title_len) {
        return Err("Enter a title of 2 to 200 characters.".to_owned());
    }
    if js_trim(description).chars().count() > 10_000 {
        return Err("Review the task details.".to_owned());
    }
    if assignee_user_id.is_empty()
        || assignee_user_id.encode_utf16().count() > 200
        || assignee_user_id.chars().any(char::is_control)
    {
        return Err(EDIT_ASSIGNEE_PLACEHOLDER.to_owned());
    }
    let due_at = if js_trim(due_date).is_empty() {
        None
    } else {
        Some(due_iso(js_trim(due_date)).ok_or_else(|| "Enter a valid due date.".to_owned())?)
    };
    let start_approvers = approver_ids(start_text)?;
    let completion_approvers = approver_ids(completion_text)?;
    task_approver_check(assignee_user_id, &start_approvers, &completion_approvers, due_date)?;
    if task_was_reviewed(detail) && start_approvers.is_empty() && completion_approvers.is_empty() {
        return Err("A reviewed task must keep at least one approval step.".to_owned());
    }
    Ok((due_at, start_approvers, completion_approvers))
}

pub fn revise_task_draft(
    detail: &ProjectTaskDetail,
    title: &str,
    description: &str,
    assignee_user_id: &str,
    due_date: &str,
    start_text: &str,
    completion_text: &str,
    reason: &str,
    key: &str,
) -> Result<ReviseProjectTask, String> {
    if !task_can_revise(detail) {
        return Err("This task cannot be revised from here.".to_owned());
    }
    let (due_at, start_approvers, completion_approvers) = task_save_fields(
        detail,
        title,
        description,
        assignee_user_id,
        due_date,
        start_text,
        completion_text,
    )?;
    let reviewed = !start_approvers.is_empty() || !completion_approvers.is_empty();
    let reason_len = js_trim(reason).chars().count();
    if reviewed && !(3..=2000).contains(&reason_len) {
        return Err("Explain the material revision; approvals will restart.".to_owned());
    }
    if !reviewed && reason_len > 2000 {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    if !task_key_ok(key) {
        return Err("Reload the project tasks and try again.".to_owned());
    }
    Ok(ReviseProjectTask {
        task_id: detail.task.id.clone(),
        project_id: detail.task.project_id.clone().unwrap_or_default(),
        title: title.to_owned(),
        description: description.to_owned(),
        assignee_user_id: assignee_user_id.to_owned(),
        due_at,
        start_approvers,
        completion_approvers,
        expected_version: detail.task.version,
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn update_task_draft(
    detail: &ProjectTaskDetail,
    title: &str,
    description: &str,
    assignee_user_id: &str,
    due_date: &str,
    start_text: &str,
    completion_text: &str,
    key: &str,
) -> Result<UpdateProjectTask, String> {
    if !task_can_update(detail) {
        return Err("This task cannot be edited from here.".to_owned());
    }
    let (due_at, start_approvers, completion_approvers) = task_save_fields(
        detail,
        title,
        description,
        assignee_user_id,
        due_date,
        start_text,
        completion_text,
    )?;
    if !task_key_ok(key) {
        return Err("Reload the project tasks and try again.".to_owned());
    }
    Ok(UpdateProjectTask {
        task_id: detail.task.id.clone(),
        project_id: detail.task.project_id.clone().unwrap_or_default(),
        title: title.to_owned(),
        description: description.to_owned(),
        assignee_user_id: assignee_user_id.to_owned(),
        due_at,
        start_approvers,
        completion_approvers,
        expected_version: detail.task.version,
        key: key.to_owned(),
    })
}

pub fn transition_binds_evidence(action: &str) -> bool {
    matches!(action, "submit" | "save-progress" | "complete")
}

pub fn evidence_ready_count(set: &AttachmentSet) -> i64 {
    set.links
        .iter()
        .filter(|link| {
            link.link_state == "draft" && link.source_state.as_deref() == Some("available")
        })
        .count() as i64
}

fn evidence_active_count(set: &AttachmentSet) -> i64 {
    set.links
        .iter()
        .filter(|link| link.link_state == "draft")
        .count() as i64
}

pub fn evidence_bindable(set: &AttachmentSet) -> bool {
    !set.id.is_empty()
        && set.state == "draft"
        && evidence_active_count(set) >= 1
        && evidence_active_count(set) >= set.required_count
        && evidence_ready_count(set) == evidence_active_count(set)
}

pub fn evidence_options(sets: &[AttachmentSet]) -> Vec<AttachmentSet> {
    sets.iter()
        .filter(|set| evidence_bindable(set))
        .cloned()
        .collect()
}

pub fn evidence_pending(sets: &[AttachmentSet]) -> bool {
    sets.iter().any(|set| {
        set.state == "draft" && evidence_active_count(set) >= 1 && !evidence_bindable(set)
    })
}

pub fn transition_task_draft(
    detail: &ProjectTaskDetail,
    action: &str,
    note: &str,
    key: &str,
) -> Result<TransitionProjectTask, String> {
    transition_task_draft_with_evidence(detail, action, note, None, key)
}

pub fn transition_task_draft_with_evidence(
    detail: &ProjectTaskDetail,
    action: &str,
    note: &str,
    evidence: Option<&AttachmentSet>,
    key: &str,
) -> Result<TransitionProjectTask, String> {
    if detail.task.version < 1 {
        return Err("Reload the project task and try again.".to_owned());
    }
    if !task_transition_actions(detail).iter().any(|seen| *seen == action) {
        return Err("Choose an action available for this task.".to_owned());
    }
    let note_len = js_trim(note).chars().count();
    if note_len > 10_000 {
        return Err("Use a shorter note.".to_owned());
    }
    if action == "cancel" && note_len == 0 {
        return Err("Explain why the task is being cancelled.".to_owned());
    }
    if action == "complete" && detail.has_completion_approvers && note_len == 0 {
        return Err("Add a completion note for the reviewer.".to_owned());
    }
    if let Some(set) = evidence {
        if !transition_binds_evidence(action) {
            return Err(
                "Attach evidence only when submitting, saving progress, or completing the task."
                    .to_owned(),
            );
        }
        if !evidence_bindable(set) {
            return Err(
                "Wait for every selected file to pass its security scan before changing the task."
                    .to_owned(),
            );
        }
    }
    if !task_key_ok(key) {
        return Err("Reload the project tasks and try again.".to_owned());
    }
    Ok(TransitionProjectTask {
        task_id: detail.task.id.clone(),
        action: action.to_owned(),
        expected_version: detail.task.version,
        note: note.to_owned(),
        attachment_set_id: evidence.map(|set| set.id.clone()),
        from_state: detail.task.state.clone(),
        has_start_approvers: detail.has_start_approvers,
        has_completion_approvers: detail.has_completion_approvers,
        key: key.to_owned(),
    })
}

pub fn delegate_task_draft(
    detail: &ProjectTaskDetail,
    delegate_user_id: &str,
    expires_date: &str,
    reason: &str,
    key: &str,
) -> Result<DelegateProjectTask, String> {
    if detail.task.version < 1 {
        return Err("Reload the project task and try again.".to_owned());
    }
    if !task_can_delegate(detail) {
        return Err("This task cannot be delegated from here.".to_owned());
    }
    if delegate_user_id.is_empty()
        || delegate_user_id.encode_utf16().count() > 200
        || delegate_user_id.chars().any(char::is_control)
    {
        return Err("Choose a delegate from the project members.".to_owned());
    }
    let expires_at = due_iso(js_trim(expires_date))
        .ok_or_else(|| "Enter a valid delegation expiry.".to_owned())?;
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    if !task_key_ok(key) {
        return Err("Reload the project tasks and try again.".to_owned());
    }
    Ok(DelegateProjectTask {
        task_id: detail.task.id.clone(),
        delegate_user_id: delegate_user_id.to_owned(),
        expires_at,
        expected_version: detail.task.version,
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn revoke_task_draft(
    detail: &ProjectTaskDetail,
    reason: &str,
    key: &str,
) -> Result<RevokeProjectTaskDelegation, String> {
    if detail.task.version < 1 {
        return Err("Reload the project task and try again.".to_owned());
    }
    let Some(delegation) = &detail.active_delegation else {
        return Err("This task has no active delegation to revoke.".to_owned());
    };
    if !detail.permitted_actions.iter().any(|seen| seen == "delegate") {
        return Err("This delegation cannot be revoked from here.".to_owned());
    }
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    if !task_key_ok(key) {
        return Err("Reload the project tasks and try again.".to_owned());
    }
    Ok(RevokeProjectTaskDelegation {
        task_id: detail.task.id.clone(),
        delegation_id: delegation.id.clone(),
        expected_version: detail.task.version,
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn worker_account_row(account: &WorkerAccount) -> Row {
    Row {
        id: account.id.clone(),
        title: account.name.clone(),
        sub: account.email.clone(),
    }
}

pub fn worker_account_rows(page: &WorkerAccountsPage) -> Vec<Row> {
    page.items.iter().map(worker_account_row).collect()
}

pub fn find_worker_account<'a>(
    page: &'a WorkerAccountsPage,
    id: &str,
) -> Option<&'a WorkerAccount> {
    page.items.iter().find(|account| account.id == id)
}

pub fn pick_worker_account(page: &WorkerAccountsPage, id: &str) -> Pick {
    match find_worker_account(page, id) {
        Some(account) => Pick::Show(account.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn worker_person_row(person: &WorkerPersonOption) -> Row {
    Row {
        id: person.id.clone(),
        title: person.legal_name.clone(),
        sub: join_bits(&[
            &person.engagement_id,
            &format!("Engagement version {}", person.engagement_version),
        ]),
    }
}

pub fn worker_person_rows(page: &WorkerPeoplePage) -> Vec<Row> {
    page.items.iter().map(worker_person_row).collect()
}

pub fn find_worker_person<'a>(
    page: &'a WorkerPeoplePage,
    id: &str,
) -> Option<&'a WorkerPersonOption> {
    page.items.iter().find(|person| person.id == id)
}

pub fn pick_worker_person(page: &WorkerPeoplePage, id: &str) -> Pick {
    match find_worker_person(page, id) {
        Some(person) => Pick::Show(person.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn worker_actions(view: &WorkerStartupView) -> Vec<&'static str> {
    if !view.available {
        return Vec::new();
    }
    let mut actions = Vec::new();
    if view.can_prepare {
        actions.push("create-worker");
    }
    if view.can_link {
        actions.push("link-worker");
    }
    if view.can_preview_placement {
        actions.push("preview-placement");
    }
    if view.can_cancel_placement {
        actions.push("cancel-placement");
    }
    actions
}

pub fn worker_action_label(action: &str) -> &'static str {
    match action {
        "create-worker" => "Prepare employee profile",
        "link-worker" => "Link original employee profile",
        "preview-placement" => "Prepare placement",
        "cancel-placement" => "Cancel future placement",
        _ => "Worker action",
    }
}

pub fn worker_readiness_text(readiness: &str) -> &'static str {
    match readiness {
        "selection-required" => "Choose and review an actual Company account.",
        "account-required" => {
            "The selected Company account is unavailable. Ask its authorized administrator to prepare it normally."
        }
        "schema-required" => {
            "Worker preparation is not ready. Contact your administrator to finish setup."
        }
        "person-required" => "This account needs its reviewed employee profile.",
        "link-required" => {
            "Explicitly review and link the original employee profile before placement."
        }
        "placement-required" => {
            "Prepare and preview the employee placement with original HR authority."
        }
        "placement-pending" => {
            "The placement is scheduled. Refresh to check its actual effective state."
        }
        "ready" => "The worker is ready for Projects.",
        "ambiguous" => {
            "The owner must review ambiguous records. No duplicate profile or automatic replacement is created."
        }
        "unsupported-person" => "The original worker profile needs HR review.",
        "authority-required" => {
            "Ask a current Company HR and organization administrator to prepare the worker. An ordinary Project role cannot edit personnel records."
        }
        "purchase-required" => {
            "Current Projects and included worker-reference purchases are required."
        }
        _ => "Review the current worker status.",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkerFields {
    pub legal_name: String,
    pub preferred_name: String,
    pub phone: String,
    pub work_email: String,
    pub work_phone: String,
    pub country_code: String,
    pub branch_id: String,
    pub department_id: String,
    pub job_title: String,
    pub employment_type: String,
    pub start_date: String,
    pub currency: String,
    pub manager_person_id: String,
    pub level_id: String,
    pub position_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerCancelDraft {
    pub person_id: String,
    pub case_id: String,
    pub expected_version: i64,
    pub key: String,
}

pub fn prepare_worker_key(nonce: &str) -> String {
    format!("proj-worker-prep-{nonce}")
}

pub fn link_worker_key(nonce: &str) -> String {
    format!("proj-worker-link-{nonce}")
}

pub fn cancel_worker_key(nonce: &str, expected_version: i64) -> String {
    format!("proj-worker-cancel-{nonce}-v{expected_version}")
}

fn worker_trim_len(value: &str) -> usize {
    js_trim(value).len()
}

fn worker_opt(value: &str) -> Option<String> {
    let trimmed = js_trim(value);
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn worker_hex64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn create_worker_draft(
    view: &WorkerStartupView,
    fields: &WorkerFields,
    key: &str,
) -> Result<PrepareWorker, String> {
    let Some(account) = &view.account else {
        return Err("Explicitly review the selected Company account first.".to_owned());
    };
    let Some(context_key) = &view.context_key else {
        return Err("Explicitly review the selected Company account first.".to_owned());
    };
    if !view.can_prepare {
        return Err(
            "This worker cannot be prepared yet. Reload the worker status and try again."
                .to_owned(),
        );
    }
    if !worker_actions(view)
        .iter()
        .any(|seen| *seen == "create-worker")
    {
        return Err(
            "This worker cannot be prepared yet. Reload the worker status and try again."
                .to_owned(),
        );
    }
    if !(2..=200).contains(&worker_trim_len(&fields.legal_name))
        || !(2..=160).contains(&worker_trim_len(&fields.job_title))
        || fields.country_code.len() != 2
        || !fields
            .country_code
            .bytes()
            .all(|byte| byte.is_ascii_uppercase())
        || fields.branch_id.is_empty()
        || !view.branches.iter().any(|seen| seen.id == fields.branch_id)
        || due_iso(&fields.start_date).is_none()
    {
        return Err(
            "Complete the legal name, country, branch, job title and start date.".to_owned(),
        );
    }
    if !matches!(
        fields.employment_type.as_str(),
        "salaried" | "daily" | "hourly" | "shift" | "contractor"
    ) || !matches!(
        fields.currency.as_str(),
        "USD" | "EUR" | "GBP" | "THB" | "SGD" | "CAD"
    ) {
        return Err("Choose actual employment terms and currency.".to_owned());
    }
    if worker_trim_len(&fields.preferred_name) > 160
        || worker_trim_len(&fields.phone) > 60
        || worker_trim_len(&fields.work_phone) > 60
        || worker_opt(&fields.department_id)
            .is_some_and(|found| !view.departments.iter().any(|seen| seen.id == found))
        || worker_opt(&fields.manager_person_id)
            .is_some_and(|found| !view.managers.iter().any(|seen| seen.id == found))
        || worker_opt(&fields.level_id)
            .is_some_and(|found| !view.levels.iter().any(|seen| seen.id == found))
        || worker_opt(&fields.position_id)
            .is_some_and(|found| !view.positions.iter().any(|seen| seen.id == found))
        || worker_opt(&fields.reason).is_some_and(|found| !(3..=1000).contains(&found.len()))
    {
        return Err("Review the optional worker details and try again.".to_owned());
    }
    if !handoff_key_ok(key) {
        return Err("Reload the worker status and try again.".to_owned());
    }
    Ok(PrepareWorker {
        mode: "create".to_owned(),
        account_id: account.id.clone(),
        person_id: None,
        expected_version: 0,
        expected_engagement_version: None,
        context_key: context_key.clone(),
        reason: None,
        input: Some(WorkerProfile {
            legal_name: fields.legal_name.clone(),
            preferred_name: worker_opt(&fields.preferred_name),
            email: account.email.clone(),
            phone: worker_opt(&fields.phone),
            work_email: worker_opt(&fields.work_email),
            work_phone: worker_opt(&fields.work_phone),
            country_code: fields.country_code.clone(),
            branch_id: fields.branch_id.clone(),
            department_id: worker_opt(&fields.department_id),
            job_title: fields.job_title.clone(),
            worker_type: "employee".to_owned(),
            employment_type: fields.employment_type.clone(),
            start_date: fields.start_date.clone(),
            currency: fields.currency.clone(),
            manager_person_id: worker_opt(&fields.manager_person_id),
            level_id: worker_opt(&fields.level_id),
            position_id: worker_opt(&fields.position_id),
            reason: worker_opt(&fields.reason),
        }),
        key: key.to_owned(),
    })
}

pub fn link_worker_draft(
    view: &WorkerStartupView,
    reason: &str,
    key: &str,
) -> Result<PrepareWorker, String> {
    let (Some(account), Some(context_key), Some(person), Some(engagement)) = (
        &view.account,
        &view.context_key,
        &view.person,
        &view.engagement,
    ) else {
        return Err("Select the original employee profile.".to_owned());
    };
    if !view.can_link {
        return Err(
            "This worker cannot be linked yet. Reload the worker status and try again.".to_owned(),
        );
    }
    if !(3..=1000).contains(&worker_trim_len(reason)) {
        return Err("Enter a reason of 3 to 1000 characters.".to_owned());
    }
    if !handoff_key_ok(key) {
        return Err("Reload the worker status and try again.".to_owned());
    }
    Ok(PrepareWorker {
        mode: "link".to_owned(),
        account_id: account.id.clone(),
        person_id: Some(person.id.clone()),
        expected_version: person.version,
        expected_engagement_version: Some(engagement.version),
        context_key: context_key.clone(),
        reason: Some(js_trim(reason).to_owned()),
        input: None,
        key: key.to_owned(),
    })
}

pub fn placement_draft(
    view: &WorkerStartupView,
    position_id: &str,
    manager_person_id: &str,
    effective_at: i64,
    timezone: &str,
    reason: &str,
) -> Result<WorkerPlacement, String> {
    let Some(context_key) = &view.context_key else {
        return Err("Review this actual worker before preparing placement.".to_owned());
    };
    if view.person.is_none() || !view.can_preview_placement {
        return Err("Review this actual worker before preparing placement.".to_owned());
    }
    if position_id.is_empty() || !view.positions.iter().any(|seen| seen.id == position_id) {
        return Err("Choose an active position from the worker options.".to_owned());
    }
    if effective_at < 1 {
        return Err("Choose a valid effective time for the placement.".to_owned());
    }
    if !(3..=1000).contains(&worker_trim_len(reason)) {
        return Err("Enter a reason of 3 to 1000 characters.".to_owned());
    }
    let timezone = worker_opt(timezone);
    if timezone.as_deref().is_some_and(|found| found.len() > 80) {
        return Err("Review the placement timezone and try again.".to_owned());
    }
    Ok(WorkerPlacement {
        position_id: position_id.to_owned(),
        manager_person_id: worker_opt(manager_person_id),
        effective_at,
        timezone,
        reason: js_trim(reason).to_owned(),
        expected_version: 0,
        context_key: context_key.clone(),
        token: None,
    })
}

pub fn submit_placement_draft(
    view: &WorkerStartupView,
    preview: &PlacementPreview,
    draft: &WorkerPlacement,
) -> Result<WorkerPlacement, String> {
    if !view.can_submit_placement {
        return Err("Preview the exact current placement before submitting.".to_owned());
    }
    if !preview.ready || !worker_hex64(&preview.token) {
        return Err("Preview the exact current placement before submitting.".to_owned());
    }
    if view
        .context_key
        .as_deref()
        .is_some_and(|found| found != draft.context_key)
    {
        return Err("Preview the exact current placement before submitting.".to_owned());
    }
    let mut submit = draft.clone();
    submit.token = Some(preview.token.clone());
    Ok(submit)
}

pub fn cancel_worker_draft(
    view: &WorkerStartupView,
    key: &str,
) -> Result<WorkerCancelDraft, String> {
    let (Some(person), Some(placement)) = (&view.person, &view.placement) else {
        return Err("Reload the worker placement and try again.".to_owned());
    };
    if !view.can_cancel_placement {
        return Err("Reload the worker placement and try again.".to_owned());
    }
    if !handoff_key_ok(key) {
        return Err("Reload the worker placement and try again.".to_owned());
    }
    Ok(WorkerCancelDraft {
        person_id: person.id.clone(),
        case_id: placement.id.clone(),
        expected_version: placement.version,
        key: key.to_owned(),
    })
}

pub fn attachment_set_row(set: &AttachmentSet) -> Row {
    Row {
        id: set.id.clone(),
        title: set.state.clone(),
        sub: join_bits(&[
            &set.purpose_key,
            &set.component_kind,
            &day_text(set.created_at),
        ]),
    }
}

pub fn attachment_set_rows(page: &AttachmentSetPage) -> Vec<Row> {
    page.items.iter().map(attachment_set_row).collect()
}

pub fn find_attachment_set<'a>(page: &'a AttachmentSetPage, id: &str) -> Option<&'a AttachmentSet> {
    page.items.iter().find(|set| set.id == id)
}

pub fn pick_attachment_set(page: &AttachmentSetPage, id: &str) -> Pick {
    match find_attachment_set(page, id) {
        Some(set) => Pick::Show(set.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn attachment_link_row(link: &AttachmentLink) -> Row {
    Row {
        id: link.id.clone(),
        title: link.filename.clone(),
        sub: join_bits(&[
            &link.media_type,
            &link.link_state,
            &day_text(link.created_at),
        ]),
    }
}

pub fn attachment_link_rows(set: &AttachmentSet) -> Vec<Row> {
    set.links.iter().map(attachment_link_row).collect()
}

pub fn link_status_row(status: &AttachmentLinkStatus) -> Row {
    Row {
        id: status.link_id.clone(),
        title: status.link_state.clone(),
        sub: join_bits(&[
            status.source_state.as_deref().unwrap_or("no source"),
            if status.preview_available {
                "Preview ready"
            } else {
                "No preview"
            },
            &day_text(status.scan_scanned_at.unwrap_or(0)),
        ]),
    }
}

pub fn link_status_openable(status: &AttachmentLinkStatus) -> bool {
    status.source_id.is_some()
        && status.source_state.as_deref() == Some("available")
        && !matches!(status.link_state.as_str(), "withdrawn" | "expired")
        && status.withdrawn_at.is_none()
        && status.scan_scanned_at.is_some()
        && status.scan_definition_updated_at.is_some()
}

pub fn link_open_hint(status: &AttachmentLinkStatus) -> &'static str {
    if link_status_openable(status) {
        "Ready to open."
    } else if matches!(status.link_state.as_str(), "withdrawn" | "expired")
        || status.withdrawn_at.is_some()
    {
        "This file is no longer available."
    } else if status.source_state.as_deref() != Some("available") {
        "The file is still being checked or was rejected."
    } else {
        "The file has not finished its safety check."
    }
}

pub fn link_download_ready(
    link: &AttachmentLink,
    status: &AttachmentLinkStatus,
    set_id: &str,
) -> bool {
    status.link_id == link.id
        && status.set_id == set_id
        && link_status_openable(status)
        && !matches!(link.link_state.as_str(), "withdrawn" | "expired")
}

pub fn attachment_content_href(
    slug: &str,
    project_id: &str,
    link_id: &str,
    variant: &str,
) -> Option<String> {
    if slug.is_empty()
        || project_id.is_empty()
        || link_id.is_empty()
        || project_id.contains('/')
        || link_id.contains('/')
        || !matches!(variant, "original" | "preview")
    {
        return None;
    }
    Some(format!(
        "/api/v1/holdings/{}/projects/{}/attachment-links/{}/content?variant={variant}",
        erpx_client::wire::escape(slug),
        erpx_client::wire::escape(project_id),
        erpx_client::wire::escape(link_id),
    ))
}

pub fn set_bindable(set: &AttachmentSet) -> bool {
    set.state == "draft" && set.expected_target_version >= 1
}

pub fn set_project_ready(set: &AttachmentSet, project: &Project) -> bool {
    set_bindable(set)
        && project.id == set.target_id
        && project.state == "active"
        && project.version == set.expected_target_version
}

pub fn bind_attachment_key(nonce: &str) -> String {
    format!("proj-attach-bind-{nonce}")
}

fn attachment_key_ok(key: &str) -> bool {
    (8..=180).contains(&key.chars().count())
        && !key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
}

pub fn bind_attachment_draft(set: &AttachmentSet, key: &str) -> Result<BindAttachment, String> {
    if !set_bindable(set) || !attachment_key_ok(key) {
        return Err("Reload the attachment sets and try again.".to_owned());
    }
    Ok(BindAttachment {
        set_id: set.id.clone(),
        expected_target_version: set.expected_target_version,
        key: key.to_owned(),
    })
}

pub fn attachment_purposes() -> [&'static str; 3] {
    ["project_document", "deliverable", "handoff"]
}

pub fn purpose_label(purpose: &str) -> &'static str {
    match purpose {
        "deliverable" => "Deliverable",
        "handoff" => "Handoff",
        _ => "Project document",
    }
}

pub fn create_set_key(nonce: &str) -> String {
    format!("proj-attach-create-{nonce}")
}

pub fn create_set_draft(
    project: &Project,
    purpose: &str,
    component_ref: &str,
    key: &str,
) -> Result<CreateAttachmentSet, String> {
    if project.id.is_empty() || project.version < 1 {
        return Err("Reload the project and try again.".to_owned());
    }
    if project.state != "active" {
        return Err("Reload the project and try again.".to_owned());
    }
    if !attachment_purposes().contains(&purpose) {
        return Err("Choose a file purpose.".to_owned());
    }
    let trimmed = js_trim(component_ref);
    if trimmed.encode_utf16().count() > 180 || trimmed.chars().any(char::is_control) {
        return Err("Review the file context.".to_owned());
    }
    if !attachment_key_ok(key) {
        return Err("Reload the project and try again.".to_owned());
    }
    Ok(CreateAttachmentSet {
        target_type: "project".to_owned(),
        target_id: project.id.clone(),
        component_kind: "record".to_owned(),
        component_ref: if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        },
        purpose_key: purpose.to_owned(),
        expected_target_version: project.version,
        key: key.to_owned(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadFile {
    pub name: String,
    pub media_type: String,
    pub bytes: Arc<Vec<u8>>,
}

pub fn upload_media_type(name: &str, content_type: Option<&str>) -> Option<String> {
    const MEDIA: [&str; 11] = [
        "application/pdf",
        "image/jpeg",
        "image/png",
        "image/gif",
        "image/webp",
        "text/plain",
        "application/zip",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "application/msword",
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
    } else if lowered.ends_with(".gif") {
        "image/gif"
    } else if lowered.ends_with(".webp") {
        "image/webp"
    } else if lowered.ends_with(".txt") {
        "text/plain"
    } else if lowered.ends_with(".zip") {
        "application/zip"
    } else if lowered.ends_with(".docx") {
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    } else if lowered.ends_with(".xlsx") {
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    } else if lowered.ends_with(".pptx") {
        "application/vnd.openxmlformats-officedocument.presentationml.presentation"
    } else if lowered.ends_with(".doc") {
        "application/msword"
    } else {
        return None;
    };
    Some(media.to_owned())
}

pub fn upload_file_ok(file: &UploadFile) -> bool {
    let name = file.name.trim();
    !name.is_empty()
        && name.encode_utf16().count() <= 255
        && !name.chars().any(char::is_control)
        && upload_media_type(&file.name, Some(&file.media_type)).as_deref()
            == Some(file.media_type.as_str())
        && (1..=10 * 1024 * 1024).contains(&file.bytes.len())
}

pub fn reserve_file_key(nonce: &str) -> String {
    format!("proj-attach-reserve-{nonce}")
}

pub fn reserve_file_draft(
    set: &AttachmentSet,
    file: &UploadFile,
    caption: &str,
    key: &str,
) -> Result<ReserveAttachmentFile, String> {
    if !set_bindable(set) {
        return Err("Reload the attachment sets and try again.".to_owned());
    }
    if !upload_file_ok(file) {
        return Err("Select a PDF, image, or document between 1 byte and 10 MB.".to_owned());
    }
    let trimmed_caption = js_trim(caption);
    if trimmed_caption.encode_utf16().count() > 1000 {
        return Err("Review the file caption.".to_owned());
    }
    if !attachment_key_ok(key) {
        return Err("Reload the attachment sets and try again.".to_owned());
    }
    Ok(ReserveAttachmentFile {
        set_id: set.id.clone(),
        filename: file.name.trim().to_owned(),
        media_type: file.media_type.clone(),
        bytes: file.bytes.len() as i64,
        caption: if trimmed_caption.is_empty() {
            None
        } else {
            Some(trimmed_caption.to_owned())
        },
        supersedes_link_id: None,
        key: key.to_owned(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupersedeOption {
    pub set: AttachmentSet,
    pub link: AttachmentLink,
}

pub fn supersede_options(page: &AttachmentSetPage, set: &AttachmentSet) -> Vec<SupersedeOption> {
    let mut out = Vec::new();
    for found in &page.items {
        if found.state != "bound"
            || found.target_type != "project"
            || found.target_id != set.target_id
            || found.purpose_key != set.purpose_key
        {
            continue;
        }
        for link in &found.links {
            if link.link_state == "bound" {
                out.push(SupersedeOption {
                    set: found.clone(),
                    link: link.clone(),
                });
            }
        }
    }
    out
}

pub fn supersede_option_row(option: &SupersedeOption) -> Row {
    Row {
        id: option.link.id.clone(),
        title: option.link.filename.clone(),
        sub: join_bits(&[
            purpose_label(&option.set.purpose_key),
            &option.link.media_type,
            &day_text(option.link.bound_at.unwrap_or(option.link.created_at)),
        ]),
    }
}

pub fn find_supersede_option<'a>(
    options: &'a [SupersedeOption],
    link_id: &str,
) -> Option<&'a SupersedeOption> {
    options.iter().find(|option| option.link.id == link_id)
}

pub fn reserve_supersede_draft(
    set: &AttachmentSet,
    file: &UploadFile,
    caption: &str,
    superseded_set: &AttachmentSet,
    superseded: &AttachmentLink,
    key: &str,
) -> Result<ReserveAttachmentFile, String> {
    let mut draft = reserve_file_draft(set, file, caption, key)?;
    let replaceable = superseded_set.state == "bound"
        && superseded_set.target_type == "project"
        && superseded_set.target_id == set.target_id
        && superseded_set.purpose_key == set.purpose_key
        && superseded.link_state == "bound"
        && !superseded.id.is_empty()
        && superseded_set
            .links
            .iter()
            .any(|link| link.id == superseded.id);
    if !replaceable {
        return Err("Choose a bound file from this project and purpose to replace.".to_owned());
    }
    draft.supersedes_link_id = Some(superseded.id.clone());
    Ok(draft)
}

pub fn complete_upload_draft(
    reservation: &ReserveReceipt,
    file: &UploadFile,
) -> Result<CompleteAttachmentUpload, String> {
    if reservation.upload_id.is_empty() || !upload_file_ok(file) {
        return Err("Reload the upload and try again.".to_owned());
    }
    Ok(CompleteAttachmentUpload {
        upload_id: reservation.upload_id.clone(),
        media_type: file.media_type.clone(),
        bytes: file.bytes.as_ref().clone(),
    })
}

pub fn upload_status_row(status: &UploadStatus) -> Row {
    Row {
        id: status.upload_id.clone(),
        title: status.status.clone(),
        sub: join_bits(&[
            &status.link_state,
            if status.bindable {
                "Ready to bind"
            } else {
                "Not ready to bind"
            },
            &day_text(status.scanned_at.unwrap_or(0)),
        ]),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActualOption {
    pub kind: &'static str,
    pub id: String,
    pub version: i64,
}

pub fn actual_options(logs: &WorkLogPage, allocs: &CostAllocationPage) -> Vec<ActualOption> {
    let mut out = Vec::new();
    for log in &logs.items {
        if log.state == "approved" && log.version >= 1 {
            out.push(ActualOption {
                kind: "work_log",
                id: log.id.clone(),
                version: log.version,
            });
        }
    }
    for alloc in &allocs.items {
        if alloc.state == "approved" && alloc.version >= 1 {
            out.push(ActualOption {
                kind: "cost_allocation",
                id: alloc.id.clone(),
                version: alloc.version,
            });
        }
    }
    out
}

pub fn find_actual<'a>(
    options: &'a [ActualOption],
    kind: &str,
    id: &str,
) -> Option<&'a ActualOption> {
    options
        .iter()
        .find(|option| option.kind == kind && option.id == id)
}

pub fn actual_label(kind: &str) -> &'static str {
    match kind {
        "work_log" => "Work log",
        "cost_allocation" => "Cost allocation",
        _ => "Actual source",
    }
}

pub fn linkable_actual_options(
    sources: &[ActualOption],
    is_owner: Option<bool>,
) -> Vec<ActualOption> {
    if is_owner == Some(false) {
        sources
            .iter()
            .filter(|option| option.kind == "cost_allocation")
            .cloned()
            .collect()
    } else {
        sources.to_vec()
    }
}

pub fn link_panel_visible(
    is_owner: Option<bool>,
    linkable_len: usize,
    sources_ready: bool,
) -> bool {
    is_owner != Some(false) || linkable_len > 0 || !sources_ready
}

pub fn task_wbs_reload_line(
    receipt: &ProjectTaskReceipt,
    detail: &ProjectTaskDetail,
    graph: &ProjectGraph,
    wbs: &Wbs,
) -> Option<String> {
    if receipt.id != detail.task.id
        || receipt.version != detail.task.version
        || receipt.state != detail.task.state
    {
        return None;
    }
    let project_id = detail.task.project_id.as_deref()?;
    if project_id.is_empty()
        || !graph_scoped(graph, project_id)
        || !wbs_visible(project_id, Some(&Ok(Some(wbs.clone()))))
    {
        return None;
    }
    let task = graph.tasks.iter().find(|found| found.id == receipt.id)?;
    if task.version != receipt.version || task.state != receipt.state {
        return None;
    }
    match (&task.milestone_id, task.binding_version) {
        (Some(milestone_id), Some(_)) => {
            let mut hits = wbs
                .milestones
                .iter()
                .filter(|seen| seen.id == *milestone_id);
            hits.next()?;
            if hits.next().is_some() {
                return None;
            }
            Some(format!(
                "Work breakdown reloaded for {project_id}: milestone {milestone_id} present after task {} (version {}).",
                receipt.id, receipt.version
            ))
        }
        (None, None) => Some(format!(
            "Work breakdown reloaded for {project_id} after task {} (version {}).",
            receipt.id, receipt.version
        )),
        _ => None,
    }
}

pub fn assigned_task_wbs_reload_line(
    receipt: &StructureReceipt,
    project_id: &str,
    milestone_id: &str,
    graph: &ProjectGraph,
    wbs: &Wbs,
) -> Option<String> {
    assigned_task_readback_line(receipt, project_id, milestone_id, graph)?;
    if !wbs_visible(project_id, Some(&Ok(Some(wbs.clone())))) {
        return None;
    }
    let mut hits = wbs
        .milestones
        .iter()
        .filter(|seen| seen.id == milestone_id);
    let found = hits.next()?;
    if hits.next().is_some() || !assignable_package(&found.state) {
        return None;
    }
    Some(format!(
        "Work breakdown reloaded for {project_id}: milestone {milestone_id} present after task {} assignment (binding version {}).",
        receipt.task_id.as_deref()?,
        receipt.binding_version?
    ))
}

pub fn assigned_task_readback_line(
    receipt: &StructureReceipt,
    project_id: &str,
    milestone_id: &str,
    graph: &ProjectGraph,
) -> Option<String> {
    let task_id = receipt.task_id.as_deref()?;
    let binding_version = receipt.binding_version?;
    if project_id.is_empty()
        || milestone_id.is_empty()
        || task_id.is_empty()
        || receipt.id != project_id
        || receipt.status != "active"
        || binding_version < 1
        || receipt.actual_id.is_some()
        || !graph_scoped(graph, project_id)
        || !graph
            .packages
            .iter()
            .any(|package| package.milestone.id == milestone_id)
    {
        return None;
    }
    let task = graph.tasks.iter().find(|found| found.id == task_id)?;
    if task.milestone_id.as_deref() != Some(milestone_id)
        || task.binding_version != Some(binding_version)
    {
        return None;
    }
    Some(format!(
        "Recorded in the work breakdown: task {task_id} is assigned to {milestone_id}."
    ))
}

pub fn unassigned_task_readback_line(
    receipt: &StructureReceipt,
    project_id: &str,
    milestone_id: &str,
    graph: &ProjectGraph,
) -> Option<String> {
    let task_id = receipt.task_id.as_deref()?;
    if project_id.is_empty()
        || milestone_id.is_empty()
        || task_id.is_empty()
        || receipt.id != project_id
        || receipt.status != "active"
        || receipt.binding_version != Some(0)
        || receipt.actual_id.is_some()
        || !graph_scoped(graph, project_id)
        || !graph
            .packages
            .iter()
            .any(|package| package.milestone.id == milestone_id)
    {
        return None;
    }
    let task = graph.tasks.iter().find(|found| found.id == task_id)?;
    if task.milestone_id.is_some() || task.binding_version.is_some() {
        return None;
    }
    Some(format!(
        "Recorded in the work breakdown: task {task_id} is no longer assigned to {milestone_id}."
    ))
}

pub fn linked_actual_readback_line(
    receipt: &StructureReceipt,
    project_id: &str,
    milestone_id: &str,
    source_kind: &str,
    source_id: &str,
    source_version: i64,
    graph: &ProjectGraph,
) -> Option<String> {
    let actual_id = receipt.actual_id.as_deref()?;
    if project_id.is_empty()
        || milestone_id.is_empty()
        || source_id.is_empty()
        || source_version < 1
        || actual_id.is_empty()
        || !matches!(source_kind, "work_log" | "cost_allocation")
        || receipt.id != project_id
        || receipt.status != "active"
        || receipt.task_id.is_some()
        || receipt.binding_version.is_some()
        || !graph_scoped(graph, project_id)
        || !graph
            .packages
            .iter()
            .any(|package| package.milestone.id == milestone_id)
    {
        return None;
    }
    let actual = graph.actuals.iter().find(|found| found.id == actual_id)?;
    let kind_ok = match source_kind {
        "work_log" => actual.minutes.is_some(),
        "cost_allocation" => {
            graph.can_read_costs
                && actual.journal_status.as_deref() == Some("posted")
                && actual.amount_minor.is_some_and(|amount| amount > 0)
                && actual
                    .currency
                    .as_deref()
                    .is_some_and(|currency| !currency.is_empty())
        }
        _ => false,
    };
    if actual.milestone_id != milestone_id
        || actual.source_kind != source_kind
        || actual.source_id != source_id
        || actual.source_version != source_version
        || actual.current_source_version != source_version
        || actual.source_state != "approved"
        || !kind_ok
    {
        return None;
    }
    Some(format!(
        "Recorded in the work breakdown: {} {source_id} is linked to {milestone_id}.",
        actual_label(source_kind)
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskOption {
    pub id: String,
    pub title: String,
    pub state: String,
    pub version: i64,
    pub binding_version: i64,
}

fn task_option(task: &GraphTask) -> Option<TaskOption> {
    if task.id.is_empty() || task.version < 1 {
        return None;
    }
    let binding_version = task.binding_version.unwrap_or(0);
    if binding_version < 0 {
        return None;
    }
    Some(TaskOption {
        id: task.id.clone(),
        title: task.title.clone(),
        state: task.state.clone(),
        version: task.version,
        binding_version,
    })
}

pub fn assign_options(graph: &ProjectGraph, milestone_id: &str) -> Vec<TaskOption> {
    graph
        .tasks
        .iter()
        .filter(|task| task.milestone_id.as_deref() != Some(milestone_id))
        .filter_map(task_option)
        .collect()
}

pub fn unassign_options(graph: &ProjectGraph, milestone_id: &str) -> Vec<TaskOption> {
    graph
        .tasks
        .iter()
        .filter(|task| task.milestone_id.as_deref() == Some(milestone_id))
        .filter_map(task_option)
        .filter(|option| option.binding_version >= 1)
        .collect()
}

pub fn find_task_option<'a>(options: &'a [TaskOption], id: &str) -> Option<&'a TaskOption> {
    options.iter().find(|option| option.id == id)
}

pub fn graph_scoped(graph: &ProjectGraph, project_id: &str) -> bool {
    graph.project.id == project_id
        && graph
            .packages
            .iter()
            .all(|package| package.milestone.project_id == project_id)
}

pub fn graph_package_href(
    slug: &str,
    graph: &ProjectGraph,
    project_id: &str,
    milestone_id: &str,
) -> Option<String> {
    if !graph_scoped(graph, project_id)
        || !graph
            .packages
            .iter()
            .any(|package| package.milestone.id == milestone_id)
    {
        return None;
    }
    Some(record_link_href(&project_record_link(
        slug,
        project_id,
        "structure",
    )?))
}

pub fn graph_task_href(
    slug: &str,
    graph: &ProjectGraph,
    project_id: &str,
    task_id: &str,
) -> Option<String> {
    if !graph_scoped(graph, project_id) {
        return None;
    }
    let rendered = graph
        .packages
        .iter()
        .flat_map(|package| package.tasks.iter())
        .chain(graph.unassigned_tasks.iter())
        .any(|task| task.id == task_id);
    if !rendered {
        return None;
    }
    Some(record_link_href(&project_record_link(
        slug,
        project_id,
        "tasks",
    )?))
}

pub fn graph_actual_href(
    slug: &str,
    graph: &ProjectGraph,
    project_id: &str,
    actual_id: &str,
) -> Option<String> {
    if !graph_scoped(graph, project_id)
        || !graph_visible_actuals(graph)
            .iter()
            .any(|actual| actual.id == actual_id)
    {
        return None;
    }
    Some(record_link_href(&project_record_link(
        slug,
        project_id,
        "actuals",
    )?))
}

pub fn assign_task_key(nonce: &str) -> String {
    format!("proj-structure-assign-{nonce}")
}

fn assignable_package(state: &str) -> bool {
    matches!(state, "planned" | "in_progress")
}

pub fn unassign_task_key(nonce: &str) -> String {
    format!("proj-structure-unassign-{nonce}")
}

pub fn link_actual_key(nonce: &str) -> String {
    format!("proj-structure-link-{nonce}")
}

fn task_version_of(text: &str) -> Result<i64, String> {
    js_trim(text)
        .parse::<i64>()
        .ok()
        .filter(|version| *version >= 1)
        .ok_or_else(|| "Enter a task version of 1 or more.".to_owned())
}

fn binding_version_of(text: &str, min: i64) -> Result<i64, String> {
    js_trim(text)
        .parse::<i64>()
        .ok()
        .filter(|version| *version >= min)
        .ok_or_else(|| format!("Enter a binding version of {min} or more."))
}

fn structure_task_id(task_id: &str) -> Result<(), String> {
    if task_id.is_empty()
        || task_id.encode_utf16().count() > 200
        || task_id.chars().any(char::is_control)
    {
        return Err("Choose a task to assign.".to_owned());
    }
    Ok(())
}

fn structure_reason(reason: &str) -> Result<(), String> {
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    Ok(())
}

pub fn assign_task_draft(
    project_id: &str,
    expected_version: i64,
    milestone: &Milestone,
    task_id: &str,
    task_version: &str,
    binding_version: &str,
    reason: &str,
    key: &str,
) -> Result<AssignTask, String> {
    if !scope_ok(project_id, &milestone.project_id) || expected_version < 1 || milestone.version < 1 {
        return Err("Reload the work breakdown and try again.".to_owned());
    }
    if matches!(milestone.state.as_str(), "completed" | "cancelled") {
        return Err("Reopen the milestone before assigning tasks to it.".to_owned());
    }
    if !assignable_package(&milestone.state) {
        return Err("Reload the work breakdown and try again.".to_owned());
    }
    structure_task_id(task_id)?;
    structure_reason(reason)?;
    if !handoff_key_ok(key) {
        return Err("Reload the work breakdown and try again.".to_owned());
    }
    Ok(AssignTask {
        project_id: project_id.to_owned(),
        expected_version,
        task_id: task_id.to_owned(),
        task_version: task_version_of(task_version)?,
        milestone_id: milestone.id.clone(),
        milestone_version: milestone.version,
        binding_version: binding_version_of(binding_version, 0)?,
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn unassign_task_draft(
    project_id: &str,
    expected_version: i64,
    milestone: &Milestone,
    task_id: &str,
    task_version: &str,
    binding_version: &str,
    reason: &str,
    key: &str,
) -> Result<UnassignTask, String> {
    if !scope_ok(project_id, &milestone.project_id) || expected_version < 1 || milestone.version < 1 {
        return Err("Reload the work breakdown and try again.".to_owned());
    }
    if matches!(milestone.state.as_str(), "completed" | "cancelled") {
        return Err("Reopen the milestone before removing tasks from it.".to_owned());
    }
    if !assignable_package(&milestone.state) {
        return Err("Reload the work breakdown and try again.".to_owned());
    }
    structure_task_id(task_id)?;
    structure_reason(reason)?;
    if !handoff_key_ok(key) {
        return Err("Reload the work breakdown and try again.".to_owned());
    }
    Ok(UnassignTask {
        project_id: project_id.to_owned(),
        expected_version,
        task_id: task_id.to_owned(),
        task_version: task_version_of(task_version)?,
        binding_version: binding_version_of(binding_version, 1)?,
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn assign_task_option_draft(
    project_id: &str,
    expected_version: i64,
    milestone: &Milestone,
    option: &TaskOption,
    reason: &str,
    key: &str,
) -> Result<AssignTask, String> {
    assign_task_draft(
        project_id,
        expected_version,
        milestone,
        &option.id,
        &option.version.to_string(),
        &option.binding_version.to_string(),
        reason,
        key,
    )
}

pub fn child_task_assign_draft(
    project_id: &str,
    expected_version: i64,
    milestone: &Milestone,
    task_id: &str,
    task_version: i64,
    reason: &str,
    key: &str,
) -> Result<AssignTask, String> {
    assign_task_draft(
        project_id,
        expected_version,
        milestone,
        task_id,
        &task_version.to_string(),
        "0",
        reason,
        key,
    )
}

pub fn unassign_task_option_draft(
    project_id: &str,
    expected_version: i64,
    milestone: &Milestone,
    option: &TaskOption,
    reason: &str,
    key: &str,
) -> Result<UnassignTask, String> {
    unassign_task_draft(
        project_id,
        expected_version,
        milestone,
        &option.id,
        &option.version.to_string(),
        &option.binding_version.to_string(),
        reason,
        key,
    )
}

pub fn link_actual_draft(
    project_id: &str,
    expected_version: i64,
    milestone: &Milestone,
    source: &ActualOption,
    reason: &str,
    key: &str,
) -> Result<LinkActual, String> {
    if !scope_ok(project_id, &milestone.project_id) || expected_version < 1 || milestone.version < 1 {
        return Err("Reload the work breakdown and try again.".to_owned());
    }
    if !matches!(source.kind, "work_log" | "cost_allocation")
        || source.id.is_empty()
        || source.version < 1
    {
        return Err("Choose an approved project time or cost source.".to_owned());
    }
    structure_reason(reason)?;
    if !handoff_key_ok(key) {
        return Err("Reload the work breakdown and try again.".to_owned());
    }
    Ok(LinkActual {
        project_id: project_id.to_owned(),
        expected_version,
        milestone_id: milestone.id.clone(),
        milestone_version: milestone.version,
        source_kind: source.kind.to_owned(),
        source_id: source.id.clone(),
        source_version: source.version,
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn member_role(member: &ProjectMember, owner_id: Option<&str>) -> Option<&'static str> {
    match owner_id {
        Some(owner) if owner == member.user_id => Some("Project owner"),
        Some(_) => Some("Member"),
        None => None,
    }
}

pub fn member_ids(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for part in text.split(|ch| ch == ',' || ch == '\n' || ch == '\r') {
        let found = js_trim(part);
        if found.is_empty() {
            continue;
        }
        let len = found.chars().count();
        if !(1..=160).contains(&len) || found.chars().any(char::is_control) {
            return Err("Review the member list.".to_owned());
        }
        if !out.iter().any(|seen| seen == found) {
            out.push(found.to_owned());
        }
    }
    Ok(out)
}

pub fn save_draft(
    id: &str,
    title: &str,
    description: &str,
    members_text: &str,
    expected_version: i64,
) -> Result<SaveProject, String> {
    if id.is_empty() {
        return Err("Reload the project and try again.".to_owned());
    }
    if expected_version < 1 {
        return Err("Reload the project and try again.".to_owned());
    }
    let title_len = js_trim(title).chars().count();
    if !(2..=200).contains(&title_len) {
        return Err("Enter a title of 2 to 200 characters.".to_owned());
    }
    if js_trim(description).chars().count() > 10_000 {
        return Err("Review the project brief.".to_owned());
    }
    Ok(SaveProject {
        id: Some(id.to_owned()),
        title: title.to_owned(),
        description: description.to_owned(),
        member_user_ids: member_ids(members_text)?,
        expected_version,
    })
}

pub fn create_project_draft(
    title: &str,
    description: &str,
    members_text: &str,
) -> Result<SaveProject, String> {
    let title_len = js_trim(title).chars().count();
    if !(2..=200).contains(&title_len) {
        return Err("Enter a title of 2 to 200 characters.".to_owned());
    }
    if js_trim(description).chars().count() > 10_000 {
        return Err("Review the project brief.".to_owned());
    }
    Ok(SaveProject {
        id: None,
        title: title.to_owned(),
        description: description.to_owned(),
        member_user_ids: member_ids(members_text)?,
        expected_version: 1,
    })
}

pub fn save_field_error(message: &str) -> Option<&'static str> {
    match message {
        "Enter a title of 2 to 200 characters." => Some("title"),
        "Review the project brief." => Some("brief"),
        "Review the member list." => Some("members"),
        _ => None,
    }
}

pub fn save_receipt_matches(held: &SaveProject, done: &SaveReceipt) -> bool {
    match &held.id {
        Some(id) => {
            done.id == *id && held.expected_version.checked_add(1) == Some(done.version)
        }
        None => done.version == 1 && done.id == format!("project-{}", save_command_key(held)),
    }
}

pub fn save_readback_intent(
    held: &SaveProject,
    done: &SaveReceipt,
) -> Option<(SaveReceipt, SaveProject)> {
    if save_receipt_matches(held, done) {
        Some((done.clone(), held.clone()))
    } else {
        None
    }
}

pub fn create_receipt_project_id(held: &SaveProject, done: &SaveReceipt) -> Option<String> {
    if held.id.is_some() || !save_receipt_matches(held, done) {
        return None;
    }
    if done.id.is_empty()
        || done.id == "."
        || done.id == ".."
        || done.id.chars().any(char::is_control)
    {
        return None;
    }
    Some(done.id.clone())
}

pub fn member_roster_readback_line(
    receipt: &SaveReceipt,
    held: &SaveProject,
    owner_id: Option<&str>,
    reread: Option<&Project>,
    page: &MemberPage,
) -> Option<String> {
    if !save_receipt_matches(held, receipt) {
        return None;
    }
    let found = reread?;
    if found.id != receipt.id
        || found.version != receipt.version
        || found.state != "active"
        || found.owner.is_empty()
        || found.title.as_str() != js_trim(&held.title)
        || found.description.as_str() != js_trim(&held.description)
        || owner_id.is_some_and(|owner| owner.is_empty() || found.owner != owner)
    {
        return None;
    }
    let mut expected: Vec<String> = Vec::new();
    for user_id in &held.member_user_ids {
        let len = user_id.chars().count();
        if !(1..=160).contains(&len) || user_id.chars().any(char::is_control) {
            return None;
        }
        if !expected.iter().any(|seen| seen == user_id) {
            expected.push(user_id.clone());
        }
    }
    if expected.len() > 200 || page.items.len() > 200 {
        return None;
    }
    let mut recorded: Vec<String> = Vec::new();
    for member in &page.items {
        let len = member.user_id.chars().count();
        if !(1..=160).contains(&len)
            || member.user_id.chars().any(char::is_control)
            || recorded.iter().any(|seen| seen == &member.user_id)
        {
            return None;
        }
        recorded.push(member.user_id.clone());
    }
    if recorded.len() != expected.len()
        || recorded
            .iter()
            .any(|found| !expected.iter().any(|want| want == found))
    {
        return None;
    }
    Some(format!(
        "Recorded members for project {}: {} assigned.",
        receipt.id,
        recorded.len()
    ))
}

pub fn save_resume_id(held: &SaveProject) -> Option<String> {
    match &held.id {
        Some(id) if !id.is_empty() => Some(id.clone()),
        Some(_) => None,
        None => Some(format!("project-{}", save_command_key(held))),
    }
}

pub fn save_resume_row_receipt(
    held: &SaveProject,
    current: &Project,
) -> Option<SaveReceipt> {
    let done = SaveReceipt {
        id: current.id.clone(),
        version: current.version,
    };
    if !save_receipt_matches(held, &done)
        || js_trim(&current.title) != js_trim(&held.title)
        || js_trim(&current.description) != js_trim(&held.description)
    {
        return None;
    }
    Some(done)
}

pub fn save_resume_receipt(
    held: &SaveProject,
    current: &Project,
    members: &MemberPage,
) -> Option<SaveReceipt> {
    let done = save_resume_row_receipt(held, current)?;
    member_roster_readback_line(&done, held, None, Some(current), members)?;
    Some(done)
}

async fn save_resumed_outcome(
    port: &Arc<dyn ProjectsPort>,
    draft: &SaveProject,
    error: ProjectsError,
) -> Result<Option<SaveReceipt>, ProjectsError> {
    if !outcome_unknown(&error) {
        return Err(error);
    }
    let Some(id) = save_resume_id(draft) else {
        return Err(error);
    };
    let current = match port.get_project(&id).await {
        Ok(Some(current)) => current,
        _ => return Err(error),
    };
    match save_resume_row_receipt(draft, &current) {
        Some(done) => Ok(Some(done)),
        None => Err(error),
    }
}

pub fn save_pending(held: bool, has_receipt: bool, has_error: bool) -> bool {
    held && !has_receipt && !has_error
}

fn project_frozen(state: &str) -> bool {
    state != "active"
}

pub fn milestone_actions(state: &str) -> Vec<&'static str> {
    match state {
        "planned" => vec!["start", "complete", "cancel"],
        "in_progress" => vec!["complete", "cancel"],
        "completed" => vec!["reopen"],
        _ => Vec::new(),
    }
}

pub fn milestone_actions_for(milestone: &Milestone) -> Vec<&'static str> {
    milestone_actions(&milestone.state)
        .into_iter()
        .filter(|action| {
            milestone.blocked_by.is_empty() || !matches!(*action, "start" | "complete")
        })
        .collect()
}

fn closure_pending(state: &str) -> bool {
    !matches!(state, "completed" | "cancelled")
}

pub fn open_child_packages(milestones: &[Milestone], parent_id: &str) -> Vec<Row> {
    if parent_id.is_empty() {
        return Vec::new();
    }
    milestones
        .iter()
        .filter(|milestone| {
            milestone.parent_milestone_id.as_deref() == Some(parent_id)
                && closure_pending(&milestone.state)
        })
        .map(milestone_row)
        .collect()
}

pub fn open_package_tasks(graph: &ProjectGraph, milestone_id: &str) -> Vec<Row> {
    if milestone_id.is_empty() {
        return Vec::new();
    }
    graph
        .tasks
        .iter()
        .filter(|task| {
            task.milestone_id.as_deref() == Some(milestone_id) && closure_pending(&task.state)
        })
        .map(graph_task_row)
        .collect()
}

pub fn milestone_placed_readback_line(
    project_id: &str,
    receipt_id: &str,
    receipt_version: i64,
    expected_receipt_version: i64,
    expected_state: &str,
    title: &str,
    description: &str,
    owner_user_id: &str,
    due_at: &str,
    parent_milestone_id: Option<&str>,
    ordinal_position: i64,
    depends_on_ids: &[String],
    page: &MilestonePage,
) -> Option<String> {
    if project_id.is_empty()
        || receipt_id.is_empty()
        || expected_receipt_version < 1
        || receipt_version != expected_receipt_version
        || !matches!(expected_state, "planned" | "in_progress")
        || !(0..=1_000_000).contains(&ordinal_position)
        || parent_milestone_id == Some(receipt_id)
    {
        return None;
    }
    let mut hits = page.items.iter().filter(|seen| seen.id == receipt_id);
    let found = hits.next()?;
    if hits.next().is_some()
        || found.project_id != project_id
        || found.version != receipt_version
        || found.state != expected_state
    {
        return None;
    }
    if found.title.as_str() != js_trim(title)
        || found.description.as_str() != js_trim(description)
        || found.owner_user_id != owner_user_id
    {
        return None;
    }
    let wanted_due = match due_at.strip_suffix('Z') {
        Some(head) if !due_at.contains('.') => format!("{head}.000Z"),
        _ => due_at.to_owned(),
    };
    if due_iso_at(found.due_at).as_deref() != Some(wanted_due.as_str()) {
        return None;
    }
    if found.parent_milestone_id.as_deref() != parent_milestone_id
        || found.ordinal_position != ordinal_position
        || found.depends_on_ids.len() != found.depends_on.len()
    {
        return None;
    }
    let parent_title = match parent_milestone_id {
        None => None,
        Some(parent_id) => {
            let mut parents = page.items.iter().filter(|seen| seen.id == parent_id);
            let parent = parents.next()?;
            if parents.next().is_some()
                || parent.project_id != project_id
                || !matches!(parent.state.as_str(), "planned" | "in_progress")
            {
                return None;
            }
            Some(parent.title.clone())
        }
    };
    let mut saved_ids = found.depends_on_ids.clone();
    let mut expected_ids = depends_on_ids.to_vec();
    saved_ids.sort();
    expected_ids.sort();
    if saved_ids != expected_ids
        || saved_ids.windows(2).any(|pair| pair[0] == pair[1])
        || expected_ids.windows(2).any(|pair| pair[0] == pair[1])
        || saved_ids
            .iter()
            .any(|dependency| dependency.is_empty() || dependency == receipt_id)
    {
        return None;
    }
    let mut fresh_titles = Vec::with_capacity(depends_on_ids.len());
    for dependency_id in depends_on_ids {
        let mut dependencies = page.items.iter().filter(|seen| seen.id == *dependency_id);
        let dependency = dependencies.next()?;
        if dependencies.next().is_some()
            || dependency.project_id != project_id
            || dependency.state == "cancelled"
        {
            return None;
        }
        fresh_titles.push(dependency.title.clone());
    }
    let mut saved = found.depends_on.clone();
    let mut expected = fresh_titles;
    saved.sort();
    expected.sort();
    if saved != expected {
        return None;
    }
    let mut blocked = found.blocked_by.clone();
    blocked.sort();
    for blocked_title in blocked {
        if let Some(at) = saved.iter().position(|seen| seen == &blocked_title) {
            saved.remove(at);
        } else {
            return None;
        }
    }
    let placed = match &parent_title {
        Some(parent) => format!("placed under {parent} at order {}", found.ordinal_position),
        None => format!("placed at top level at order {}", found.ordinal_position),
    };
    if found.depends_on.is_empty() {
        Some(format!(
            "Milestone {} is now {} (version {}), {}. No prerequisites are recorded.",
            found.id, found.state, found.version, placed
        ))
    } else {
        Some(format!(
            "Milestone {} is now {} (version {}), {}. Prerequisites: {}.",
            found.id,
            found.state,
            found.version,
            placed,
            found.depends_on.join(", ")
        ))
    }
}

pub fn milestone_move_readback_line(
    project_id: &str,
    receipt_id: &str,
    receipt_version: i64,
    expected_state: &str,
    expected_parent: Option<Option<&str>>,
    graph: &ProjectGraph,
    wbs: &Wbs,
) -> Option<String> {
    if project_id.is_empty()
        || receipt_id.is_empty()
        || receipt_version < 1
        || !matches!(expected_state, "planned" | "in_progress")
        || wbs.project.id != project_id
        || !graph_scoped(graph, project_id)
        || wbs
            .milestones
            .iter()
            .any(|seen| seen.project_id != project_id)
    {
        return None;
    }
    let mut packages = graph
        .packages
        .iter()
        .filter(|seen| seen.milestone.id == receipt_id);
    let package = packages.next()?;
    if packages.next().is_some()
        || package.milestone.version != receipt_version
        || package.milestone.state != expected_state
        || !(0..=30).contains(&package.depth)
    {
        return None;
    }
    let mut rows = wbs
        .milestones
        .iter()
        .filter(|seen| seen.id == receipt_id);
    let row = rows.next()?;
    if rows.next().is_some() || row.version != receipt_version || row.state != expected_state {
        return None;
    }
    let segments: Vec<&str> = package.wbs.split('.').collect();
    if segments.len() as i64 != package.depth + 1
        || segments.iter().any(|seen| {
            seen.parse::<i64>()
                .map_or(true, |value| value < 1 || value.to_string() != *seen)
        })
    {
        return None;
    }
    let mut codes: Vec<&str> = graph.packages.iter().map(|seen| seen.wbs.as_str()).collect();
    codes.sort();
    if codes.windows(2).any(|pair| pair[0] == pair[1]) {
        return None;
    }
    let contains_into = graph
        .edges
        .iter()
        .filter(|seen| seen.kind == "contains" && seen.to == receipt_id)
        .count();
    match expected_parent {
        Some(None) => {
            if package.depth != 0 || contains_into != 0 {
                return None;
            }
            Some(format!(
                "Milestone {} is now top-level work package {} (version {}).",
                package.milestone.id, package.wbs, package.milestone.version
            ))
        }
        Some(Some(parent_id)) => {
            if parent_id.is_empty()
                || parent_id == receipt_id
                || contains_into != 1
                || !graph.edges.iter().any(|seen| {
                    seen.kind == "contains" && seen.from == parent_id && seen.to == receipt_id
                })
            {
                return None;
            }
            let mut parents = graph
                .packages
                .iter()
                .filter(|seen| seen.milestone.id == parent_id);
            let parent = parents.next()?;
            let prefix = format!("{}.", parent.wbs);
            let tail = package.wbs.strip_prefix(&prefix)?;
            if parents.next().is_some()
                || package.depth != parent.depth + 1
                || tail.is_empty()
                || tail.contains('.')
                || tail
                    .parse::<i64>()
                    .map_or(true, |value| value < 1 || value.to_string() != tail)
            {
                return None;
            }
            Some(format!(
                "Milestone {} is now work package {} under {} (version {}).",
                package.milestone.id, package.wbs, parent_id, package.milestone.version
            ))
        }
        None => Some(format!(
            "Milestone {} is now work package {} (version {}).",
            package.milestone.id, package.wbs, package.milestone.version
        )),
    }
}

pub fn milestone_transition_resume_receipt(
    held: &TransitionMilestone,
    prior: &Milestone,
    page: &MilestonePage,
    wbs: &Wbs,
) -> Option<TransitionReceipt> {
    if held.project_id.is_empty()
        || held.project_id != prior.project_id
        || held.milestone_id != prior.id
        || held.expected_version != prior.version
        || held.expected_version < 1
        || wbs.project.id != held.project_id
    {
        return None;
    }
    if !milestone_actions_for(prior)
        .iter()
        .any(|seen| *seen == held.action)
    {
        return None;
    }
    let state = transition_next_state(&held.action)?;
    let version = held.expected_version.checked_add(1)?;
    let mut page_hits = page
        .items
        .iter()
        .filter(|seen| seen.id == held.milestone_id);
    let found = page_hits.next()?;
    if page_hits.next().is_some()
        || found.project_id != held.project_id
        || found.version != version
        || found.state != state
    {
        return None;
    }
    let mut wbs_hits = wbs
        .milestones
        .iter()
        .filter(|seen| seen.id == held.milestone_id);
    let wbs_found = wbs_hits.next()?;
    if wbs_hits.next().is_some()
        || wbs_found.project_id != held.project_id
        || wbs_found.version != version
        || wbs_found.state != state
    {
        return None;
    }
    Some(TransitionReceipt {
        id: held.milestone_id.clone(),
        version,
        state: state.to_owned(),
    })
}

async fn milestone_transition_resumed_outcome(
    port: &Arc<dyn ProjectsPort>,
    draft: &TransitionMilestone,
    prior: &Milestone,
    error: ProjectsError,
) -> Result<Option<TransitionReceipt>, ProjectsError> {
    if !outcome_unknown(&error) {
        return Err(error);
    }
    let page = match port.list_milestones(&draft.project_id).await {
        Ok(page) => page,
        _ => return Err(error),
    };
    let Some(wbs) = port.get_wbs(&draft.project_id).await.ok().flatten() else {
        return Err(error);
    };
    match milestone_transition_resume_receipt(draft, prior, &page, &wbs) {
        Some(receipt) => Ok(Some(receipt)),
        None => Err(error),
    }
}

pub fn action_label(action: &str) -> &'static str {
    match action {
        "start" => "Start",
        "complete" => "Complete",
        "reopen" => "Reopen",
        "cancel" => "Cancel",
        _ => "Transition",
    }
}

pub fn tab_id(tab: &str) -> String {
    format!("proj-tab-{tab}")
}

pub fn tab_label(tab: &str) -> &'static str {
    match tab {
        "details" => "Details",
        "milestones" => "Milestones",
        "tasks" => "Tasks",
        "structure" => "Structure",
        "actuals" => "Actuals",
        "handoff" => "Handoff",
        "documents" => "Documents",
        "workers" => "Workers",
        "graph" => "Graph",
        _ => "Members",
    }
}

pub fn project_tabs() -> [&'static str; 10] {
    [
        "details",
        "milestones",
        "members",
        "tasks",
        "structure",
        "graph",
        "actuals",
        "handoff",
        "documents",
        "workers",
    ]
}

pub fn step_tab(current: &str, forward: bool) -> Option<&'static str> {
    let tabs = project_tabs();
    let at = tabs.iter().position(|tab| *tab == current).unwrap_or(0);
    let next = if forward {
        (at + 1) % tabs.len()
    } else if at == 0 {
        tabs.len() - 1
    } else {
        at - 1
    };
    Some(tabs[next])
}

pub fn members_tab_after_saved_reload(picked_project: bool) -> Option<&'static str> {
    if !picked_project {
        return None;
    }
    let tabs = project_tabs();
    tabs.iter().find(|tab| **tab == "members").copied()
}

pub fn transition_key(nonce: &str, expected_version: i64) -> String {
    format!("mile-trans-{nonce}-v{expected_version}")
}

fn transition_nonce() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(nonce)
    } else {
        None
    }
}

pub fn transition_draft(
    project_id: &str,
    milestone: &Milestone,
    action: &str,
    reason: &str,
    key: &str,
) -> Result<TransitionMilestone, String> {
    if !scope_ok(project_id, &milestone.project_id) || milestone.version < 1 {
        return Err("Reload the milestone and try again.".to_owned());
    }
    if !milestone.blocked_by.is_empty() && matches!(action, "start" | "complete") {
        return Err("Complete the prerequisite milestones first.".to_owned());
    }
    if !milestone_actions_for(milestone)
        .iter()
        .any(|seen| *seen == action)
    {
        return Err("Choose an action available for this milestone state.".to_owned());
    }
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    let key_len = key.chars().count();
    if !(8..=180).contains(&key_len)
        || key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("Reload the milestone and try again.".to_owned());
    }
    Ok(TransitionMilestone {
        project_id: project_id.to_owned(),
        milestone_id: milestone.id.clone(),
        action: action.to_owned(),
        expected_version: milestone.version,
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn closure_draft(
    project_id: &str,
    milestone: &Milestone,
    milestones: &[Milestone],
    open_tasks: &[Row],
    reason: &str,
    key: &str,
) -> Result<TransitionMilestone, String> {
    if !open_child_packages(milestones, &milestone.id).is_empty() {
        return Err(
            "Complete or cancel the child work packages before closing this package.".to_owned(),
        );
    }
    if !open_tasks.is_empty() {
        return Err(
            "Complete or cancel the assigned tasks before closing this package.".to_owned(),
        );
    }
    transition_draft(project_id, milestone, "complete", reason, key)
}

pub fn closure_wbs_readback_line(receipt: &TransitionReceipt, wbs: &Wbs) -> Option<String> {
    if receipt.state != "completed"
        || !wbs_visible(&wbs.project.id, Some(&Ok(Some(wbs.clone()))))
    {
        return None;
    }
    let mut hits = wbs
        .milestones
        .iter()
        .filter(|seen| seen.id == receipt.id);
    let found = hits.next()?;
    if hits.next().is_some() || found.version != receipt.version || found.state != "completed" {
        return None;
    }
    Some(format!(
        "Package {} persisted as completed (version {}) in the reloaded work breakdown.",
        receipt.id, receipt.version
    ))
}

pub fn closure_dependency_reload_line(
    receipt: &TransitionReceipt,
    page: &MilestonePage,
    wbs: &Wbs,
) -> Option<String> {
    closure_wbs_readback_line(receipt, wbs)?;
    let project_id = &wbs.project.id;
    if page
        .items
        .iter()
        .any(|seen| seen.project_id != *project_id)
    {
        return None;
    }
    let mut hits = page
        .items
        .iter()
        .filter(|seen| seen.id == receipt.id);
    let closed = hits.next()?;
    if hits.next().is_some()
        || closed.version != receipt.version
        || closed.state != "completed"
        || !closed.blocked_by.is_empty()
    {
        return None;
    }
    let title = closed.title.clone();
    let blocked = page
        .items
        .iter()
        .chain(wbs.milestones.iter())
        .any(|seen| {
            seen.depends_on_ids.iter().any(|id| id == &receipt.id)
                && seen.blocked_by.iter().any(|name| name == &title)
        });
    if blocked {
        return None;
    }
    Some(format!(
        "Dependencies reloaded for {project_id}: package {} completed (version {}) and no dependent remains blocked by it.",
        receipt.id, receipt.version
    ))
}

pub fn create_key(nonce: &str) -> String {
    format!("mile-new-{nonce}")
}

pub fn due_iso(date: &str) -> Option<String> {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let num = |start: usize, count: usize| -> Option<i64> {
        let mut value = 0_i64;
        for byte in bytes.get(start..start + count)? {
            if !byte.is_ascii_digit() {
                return None;
            }
            value = value * 10 + i64::from(*byte - b'0');
        }
        Some(value)
    };
    let year = num(0, 4)?;
    let month = num(5, 2)?;
    let day = num(8, 2)?;
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if day < 1 || day > max_day {
        return None;
    }
    Some(format!("{date}T00:00:00Z"))
}

pub fn owner_options(owner_id: Option<&str>, members: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for found in owner_id
        .into_iter()
        .chain(members.iter().map(String::as_str))
    {
        if !found.is_empty() && !out.iter().any(|seen| seen == found) {
            out.push(found.to_owned());
        }
    }
    out
}

pub fn create_draft(
    project_id: &str,
    title: &str,
    description: &str,
    due_date: &str,
    owner_user_id: &str,
    reason: &str,
    key: &str,
) -> Result<CreateMilestone, String> {
    if project_id.is_empty() {
        return Err("Reload the project and try again.".to_owned());
    }
    let title_len = js_trim(title).chars().count();
    if !(2..=200).contains(&title_len) {
        return Err("Enter a title of 2 to 200 characters.".to_owned());
    }
    if js_trim(description).chars().count() > 10_000 {
        return Err("Review the milestone details.".to_owned());
    }
    let Some(due_at) = due_iso(due_date) else {
        return Err("Enter a valid due date.".to_owned());
    };
    if owner_user_id.is_empty()
        || owner_user_id.encode_utf16().count() > 200
        || owner_user_id.chars().any(char::is_control)
    {
        return Err("Choose a milestone owner from the project members.".to_owned());
    }
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    let key_len = key.chars().count();
    if !(8..=180).contains(&key_len)
        || key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("Reload the milestones and try again.".to_owned());
    }
    Ok(CreateMilestone {
        project_id: project_id.to_owned(),
        title: title.to_owned(),
        description: description.to_owned(),
        due_at,
        owner_user_id: owner_user_id.to_owned(),
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn revise_key(nonce: &str, expected_version: i64) -> String {
    format!("mile-revise-{nonce}-v{expected_version}")
}

pub fn revise_options(
    owner_id: Option<&str>,
    members: &[String],
    current_owner: &str,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for found in std::iter::once(current_owner)
        .chain(owner_id)
        .chain(members.iter().map(String::as_str))
    {
        if !found.is_empty() && !out.iter().any(|seen| seen == found) {
            out.push(found.to_owned());
        }
    }
    out
}

pub fn due_iso_at(millis: i64) -> Option<String> {
    if millis <= 0 {
        return None;
    }
    let date = day_text(millis);
    let rem = millis % 86_400_000;
    let hour = rem / 3_600_000;
    let minute = (rem % 3_600_000) / 60_000;
    let second = (rem % 60_000) / 1_000;
    let milli = rem % 1_000;
    Some(format!(
        "{date}T{hour:02}:{minute:02}:{second:02}.{milli:03}Z"
    ))
}

pub fn revise_due_at(original_millis: i64, seed_date: &str, current_date: &str) -> Option<String> {
    if !seed_date.is_empty() && current_date == seed_date {
        due_iso_at(original_millis)
    } else {
        due_iso(current_date)
    }
}

pub fn revise_draft(
    project_id: &str,
    milestone: &Milestone,
    title: &str,
    description: &str,
    due_date: &str,
    owner_user_id: &str,
    reason: &str,
    key: &str,
) -> Result<ReviseMilestone, String> {
    if !scope_ok(project_id, &milestone.project_id) || milestone.version < 1 {
        return Err("Reload the milestone and try again.".to_owned());
    }
    if matches!(milestone.state.as_str(), "completed" | "cancelled") {
        return Err("Reopen the milestone before editing its details.".to_owned());
    }
    if !matches!(milestone.state.as_str(), "planned" | "in_progress") {
        return Err("Reload the milestone and try again.".to_owned());
    }
    let title_len = js_trim(title).chars().count();
    if !(2..=200).contains(&title_len) {
        return Err("Enter a title of 2 to 200 characters.".to_owned());
    }
    if js_trim(description).chars().count() > 10_000 {
        return Err("Review the milestone details.".to_owned());
    }
    let seed_date = if milestone.due_at > 0 {
        day_text(milestone.due_at)
    } else {
        String::new()
    };
    let Some(due_at) = revise_due_at(milestone.due_at, &seed_date, due_date) else {
        return Err("Enter a valid due date.".to_owned());
    };
    if owner_user_id.is_empty()
        || owner_user_id.encode_utf16().count() > 200
        || owner_user_id.chars().any(char::is_control)
    {
        return Err("Choose a milestone owner from the project members.".to_owned());
    }
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    let key_len = key.chars().count();
    if !(8..=180).contains(&key_len)
        || key
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("Reload the milestone and try again.".to_owned());
    }
    Ok(ReviseMilestone {
        project_id: project_id.to_owned(),
        milestone_id: milestone.id.clone(),
        title: title.to_owned(),
        description: description.to_owned(),
        due_at,
        owner_user_id: owner_user_id.to_owned(),
        expected_version: milestone.version,
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
}

pub fn parent_options(milestones: &[Milestone], exclude: Option<&str>) -> Vec<Row> {
    milestones
        .iter()
        .filter(|milestone| {
            milestone.id != exclude.unwrap_or_default()
                && matches!(milestone.state.as_str(), "planned" | "in_progress")
        })
        .map(|milestone| Row {
            id: milestone.id.clone(),
            title: milestone.title.clone(),
            sub: milestone.state.clone(),
        })
        .collect()
}

pub fn dependency_options(milestones: &[Milestone], exclude: Option<&str>) -> Vec<Row> {
    milestones
        .iter()
        .filter(|milestone| {
            milestone.id != exclude.unwrap_or_default() && milestone.state != "cancelled"
        })
        .map(|milestone| Row {
            id: milestone.id.clone(),
            title: milestone.title.clone(),
            sub: milestone.state.clone(),
        })
        .collect()
}

pub fn prerequisite_seed(milestone: &Milestone, milestones: &[Milestone]) -> Vec<String> {
    let offered: Vec<String> = dependency_options(milestones, Some(&milestone.id))
        .into_iter()
        .map(|row| row.id)
        .collect();
    let mut seed = Vec::new();
    for dependency in &milestone.depends_on_ids {
        if offered.iter().any(|seen| seen == dependency)
            && !seed.iter().any(|seen| seen == dependency)
        {
            seed.push(dependency.clone());
        }
    }
    seed
}

pub fn blocked_predecessor_rows(milestone: &Milestone, milestones: &[Milestone]) -> Vec<Row> {
    let mut rows = Vec::new();
    for dependency_id in &milestone.depends_on_ids {
        if dependency_id == &milestone.id
            || rows.iter().any(|row: &Row| row.id == *dependency_id)
        {
            continue;
        }
        let Some(predecessor) = milestones.iter().find(|seen| {
            seen.id == *dependency_id
                && seen.project_id == milestone.project_id
                && seen.state != "completed"
                && milestone
                    .blocked_by
                    .iter()
                    .any(|title| title == &seen.title)
        }) else {
            continue;
        };
        rows.push(Row {
            id: predecessor.id.clone(),
            title: predecessor.title.clone(),
            sub: predecessor.state.clone(),
        });
    }
    rows
}

fn ordinal_of(text: &str) -> Result<i64, String> {
    let ordinal: i64 = js_trim(text)
        .parse()
        .map_err(|_| "Enter an order between 0 and 1000000.".to_owned())?;
    if !(0..=1_000_000).contains(&ordinal) {
        return Err("Enter an order between 0 and 1000000.".to_owned());
    }
    Ok(ordinal)
}

fn placement_of(
    parent: Option<&str>,
    ordinal: Option<i64>,
    depends_on: Option<&[String]>,
    self_id: Option<&str>,
) -> Result<MilestonePlacement, String> {
    let placement = MilestonePlacement {
        parent_milestone_id: parent.map(str::to_owned),
        parent_supplied: true,
        ordinal_position: ordinal,
        depends_on_milestone_ids: depends_on.map(<[String]>::to_vec),
    };
    crate::port::validate_milestone_placement(&placement, self_id)
        .map_err(|error| error_line(&error))?;
    Ok(placement)
}

pub fn create_wbs_draft(
    project_id: &str,
    title: &str,
    description: &str,
    due_date: &str,
    owner_user_id: &str,
    parent_milestone_id: Option<&str>,
    ordinal_text: &str,
    depends_on: &[String],
    reason: &str,
    key: &str,
) -> Result<(CreateMilestone, MilestonePlacement), String> {
    let draft = create_draft(
        project_id,
        title,
        description,
        due_date,
        owner_user_id,
        reason,
        key,
    )?;
    let ordinal = ordinal_of(ordinal_text)?;
    let placement = placement_of(parent_milestone_id, Some(ordinal), Some(depends_on), None)?;
    Ok((draft, placement))
}

pub fn revise_wbs_draft(
    project_id: &str,
    milestone: &Milestone,
    title: &str,
    description: &str,
    due_date: &str,
    owner_user_id: &str,
    parent_milestone_id: Option<Option<&str>>,
    ordinal_text: &str,
    depends_on: Option<&[String]>,
    reason: &str,
    key: &str,
) -> Result<(ReviseMilestone, MilestonePlacement), String> {
    let draft = revise_draft(
        project_id,
        milestone,
        title,
        description,
        due_date,
        owner_user_id,
        reason,
        key,
    )?;
    let ordinal = if js_trim(ordinal_text).is_empty() {
        None
    } else {
        Some(ordinal_of(ordinal_text)?)
    };
    let placement = match parent_milestone_id {
        Some(parent) => placement_of(parent, ordinal, depends_on, Some(&milestone.id))?,
        None => {
            let mut placement = placement_of(None, ordinal, depends_on, Some(&milestone.id))?;
            placement.parent_supplied = false;
            placement
        }
    };
    Ok((draft, placement))
}

#[cfg(target_arch = "wasm32")]
fn focus_id(id: &str) {
    document::eval(&format!("document.getElementById({id:?})?.focus();"));
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_id(_id: &str) {}

fn tile<T>(value: View<T>, pending: bool, of: impl Fn(&T) -> (usize, String)) -> (String, String) {
    if pending {
        return ("…".to_owned(), "Loading".to_owned());
    }
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, caption) = of(page);
            (count.to_string(), caption)
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "proj-head",
            p { class: "proj-eyebrow", "Projects · {slug}" }
            h1 { class: "proj-title", "{title}" }
        }
    }
}

fn fail_block(error: &ProjectsError, retry: Callback<()>) -> Element {
    if *error == ProjectsError::Unauthorized {
        rsx! {
            div { class: "proj-signin", role: "alert",
                p { class: "proj-signin-title", "Sign-in required" }
                p { class: "proj-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "proj-btn proj-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "proj-load-error",
                p { class: "proj-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn write_fail_block(error: &ProjectsError, retry: Callback<()>, check: Callback<()>) -> Element {
    if let ProjectsError::Unavailable(message) = error {
        rsx! {
            div { class: "proj-load-error",
                p { class: "proj-error", role: "alert", "Result unknown. Do not submit again yet." }
                p { class: "proj-muted", "The change may have been saved before the connection failed. Reload and check the current state first. Submit again only if the change is still missing." }
                if !message.is_empty() {
                    p { class: "proj-muted", "{message}" }
                }
                button {
                    class: "proj-btn proj-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Retry same request"
                }
                button {
                    class: "proj-btn proj-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Reload and check current state"
                }
            }
        }
    } else {
        fail_block(error, retry)
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "proj-empty",
            p { class: "proj-empty-title", "{title}" }
            p { class: "proj-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

fn record_unavailable() -> Element {
    rsx! {
        div { class: "proj-empty", role: "alert",
            p { class: "proj-empty-title", "Record unavailable" }
            p { class: "proj-muted", "{RECORD_UNAVAILABLE_TEXT}" }
        }
    }
}

fn root_unavailable() -> Element {
    rsx! {
        div { class: "proj-empty", role: "alert",
            p { class: "proj-empty-title", "Projects unavailable" }
            p { class: "proj-muted", "{ROOT_UNAVAILABLE_TEXT}" }
        }
    }
}

fn root_block(error: Option<&ProjectsError>, retry: Callback<()>) -> Element {
    match error {
        Some(error) => fail_block(error, retry),
        None => root_unavailable(),
    }
}

fn record_shell(slug: &str, back_href: Option<String>, body: Element) -> Element {
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Project", slug)}
            section { class: "proj-card", aria_label: "Project record",
                if let Some(href) = &back_href {
                    a { class: "proj-muted", href: "{href}", "← Projects" }
                }
                {body}
            }
        }
    }
}

fn project_detail(project: &Project) -> Element {
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Title" } dd { "{project.title}" } }
            div { class: "proj-field", dt { "Description" } dd { "{project.description}" } }
            div { class: "proj-field", dt { "Owner" } dd { "{project.owner}" } }
            div { class: "proj-field", dt { "State" } dd { "{project.state}" } }
            div { class: "proj-field", dt { "Version" } dd { "{project.version}" } }
            div { class: "proj-field", dt { "Updated" } dd { "{day_text(project.updated_at)}" } }
        }
    }
}

fn milestone_detail(milestone: &Milestone) -> Element {
    let depends = milestone.depends_on.join(", ");
    let blocked = milestone.blocked_by.join(", ");
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Title" } dd { "{milestone.title}" } }
            div { class: "proj-field", dt { "Description" } dd { "{milestone.description}" } }
            div { class: "proj-field", dt { "State" } dd { "{milestone.state}" } }
            div { class: "proj-field", dt { "Version" } dd { "{milestone.version}" } }
            div { class: "proj-field", dt { "Due" } dd { "{day_text(milestone.due_at)}" } }
            div { class: "proj-field", dt { "Owner" } dd { "{milestone.owner}" } }
            div { class: "proj-field", dt { "Depends on" } dd { "{depends}" } }
            div { class: "proj-field", dt { "Blocked by" } dd { "{blocked}" } }
        }
    }
}

fn project_task_detail(task: &ProjectTask) -> Element {
    let due = task
        .due_at
        .map(day_text)
        .unwrap_or_else(|| "No due date".to_owned());
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Title" } dd { "{task.title}" } }
            div { class: "proj-field", dt { "Description" } dd { "{task.description}" } }
            div { class: "proj-field", dt { "State" } dd { "{project_task_state_label(&task.state)}" } }
            div { class: "proj-field", dt { "Assignee" } dd { "{task.assignee_user_id}" } }
            div { class: "proj-field", dt { "Creator" } dd { "{task.creator_user_id}" } }
            div { class: "proj-field", dt { "Due" } dd { "{due}" } }
            div { class: "proj-field", dt { "Version" } dd { "{task.version}" } }
            div { class: "proj-field", dt { "Updated" } dd { "{day_text(task.updated_at)}" } }
        }
    }
}

fn work_log_detail(log: &WorkLog) -> Element {
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Work date" } dd { "{log.work_date}" } }
            div { class: "proj-field", dt { "User" } dd { "{log.user_id}" } }
            div { class: "proj-field", dt { "Minutes" } dd { "{log.minutes}" } }
            div { class: "proj-field", dt { "State" } dd { "{log.state}" } }
            div { class: "proj-field", dt { "Version" } dd { "{log.version}" } }
            div { class: "proj-field", dt { "Reviewed by" } dd { "{log.reviewed_by}" } }
            div { class: "proj-field", dt { "Rejection reason" } dd { "{log.rejection_reason}" } }
            div { class: "proj-field", dt { "Updated" } dd { "{day_text(log.updated_at)}" } }
        }
    }
}

fn cost_allocation_detail(alloc: &CostAllocation) -> Element {
    let amount = join_bits(&[&alloc.amount, &alloc.currency]);
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Amount" } dd { "{amount}" } }
            div { class: "proj-field", dt { "State" } dd { "{alloc.state}" } }
            div { class: "proj-field", dt { "Version" } dd { "{alloc.version}" } }
            div { class: "proj-field", dt { "Created by" } dd { "{alloc.created_by}" } }
            div { class: "proj-field", dt { "Approved by" } dd { "{alloc.approved_by}" } }
            div { class: "proj-field", dt { "Rejection reason" } dd { "{alloc.rejection_reason}" } }
            div { class: "proj-field", dt { "Journal" } dd { "{alloc.journal_number}" } }
            div { class: "proj-field", dt { "Entry date" } dd { "{alloc.entry_date}" } }
            div { class: "proj-field", dt { "Account" } dd { "{join_bits(&[&alloc.account_code, &alloc.account_name])}" } }
        }
    }
}

fn cost_source_detail(source: &CostSource) -> Element {
    let debit = join_bits(&[&source.debit, &source.currency]);
    let remaining = join_bits(&[&source.remaining, &source.currency]);
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Journal" } dd { "{source.journal_number}" } }
            div { class: "proj-field", dt { "Entry date" } dd { "{source.entry_date}" } }
            div { class: "proj-field", dt { "Account" } dd { "{join_bits(&[&source.account_code, &source.account_name])}" } }
            div { class: "proj-field", dt { "Description" } dd { "{source.description}" } }
            div { class: "proj-field", dt { "Debit" } dd { "{debit}" } }
            div { class: "proj-field", dt { "Remaining" } dd { "{remaining}" } }
        }
    }
}

fn member_detail(member: &ProjectMember, owner_id: Option<&str>) -> Element {
    let role = member_role(member, owner_id).unwrap_or_default();
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "User" } dd { "{member.user_id}" } }
            if !role.is_empty() {
                div { class: "proj-field", dt { "Role" } dd { "{role}" } }
            }
        }
    }
}

fn worker_startup_detail(view: &WorkerStartupView) -> Element {
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Readiness" } dd { "{worker_readiness_text(&view.readiness)}" } }
            div { class: "proj-field", dt { "Schema ready" } dd { "{view.schema_available}" } }
            if let Some(account) = &view.account {
                div { class: "proj-field", dt { "Account" } dd { "{account.name} · {account.email}" } }
            }
            if let Some(person) = &view.person {
                div { class: "proj-field", dt { "Employee" } dd { "{person.legal_name} (version {person.version})" } }
            }
            if let Some(engagement) = &view.engagement {
                div { class: "proj-field", dt { "Engagement" } dd { "{engagement.job_title} · {engagement.status} · starts {engagement.start_date} · {engagement.currency}" } }
            }
            if let Some(placement) = &view.placement {
                div { class: "proj-field", dt { "Placement" } dd { "{placement.status} · version {placement.version} · effective {day_text(placement.effective_at)}" } }
            }
            div { class: "proj-field", dt { "Branches" } dd { "{view.branches.len()}" } }
            div { class: "proj-field", dt { "Positions" } dd { "{view.positions.len()}" } }
            div { class: "proj-field", dt { "Managers" } dd { "{view.managers.len()}" } }
        }
    }
}

fn handoff_detail(handoff: &HandoffView) -> Element {
    let decided_at = handoff.decided_at.map(day_text).unwrap_or_default();
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Status" } dd { "{handoff.status}" } }
            div { class: "proj-field", dt { "Version" } dd { "{handoff.version}" } }
            div { class: "proj-field", dt { "Recipient" } dd { "{handoff.recipient_id}" } }
            div { class: "proj-field", dt { "Prepared by" } dd { "{handoff.prepared_by}" } }
            div { class: "proj-field", dt { "Prepared" } dd { "{day_text(handoff.prepared_at)}" } }
            div { class: "proj-field", dt { "Source version" } dd { "{handoff.source_project_version}" } }
            div { class: "proj-field", dt { "Approved minutes" } dd { "{handoff.approved_minutes}" } }
            div { class: "proj-field", dt { "Evidence" } dd { "{handoff.evidence}" } }
            div { class: "proj-field", dt { "Snapshot" } dd { "{handoff.snapshot_sha256}" } }
            if !handoff.decided_by.is_empty() {
                div { class: "proj-field", dt { "Decided by" } dd { "{handoff.decided_by}" } }
            }
            if !decided_at.is_empty() {
                div { class: "proj-field", dt { "Decided" } dd { "{decided_at}" } }
            }
            if !handoff.decision_reason.is_empty() {
                div { class: "proj-field", dt { "Decision reason" } dd { "{handoff.decision_reason}" } }
            }
        }
    }
}

fn attachment_set_detail(set: &AttachmentSet) -> Element {
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "State" } dd { "{set.state}" } }
            div { class: "proj-field", dt { "Purpose" } dd { "{set.purpose_key}" } }
            div { class: "proj-field", dt { "Component" } dd { "{set.component_kind}" } }
            div { class: "proj-field", dt { "Expected version" } dd { "{set.expected_target_version}" } }
            div { class: "proj-field", dt { "Policy version" } dd { "{set.policy_version}" } }
            div { class: "proj-field", dt { "Classification" } dd { "{set.classification}" } }
            div { class: "proj-field", dt { "Required" } dd { "{set.required_count}" } }
            div { class: "proj-field", dt { "Max files" } dd { "{set.max_files}" } }
            div { class: "proj-field", dt { "Created" } dd { "{day_text(set.created_at)}" } }
            div { class: "proj-field", dt { "Updated" } dd { "{day_text(set.updated_at)}" } }
        }
    }
}

pub fn wbs_milestone_sub(milestone: &Milestone) -> String {
    let overdue = if milestone.overdue { "Overdue" } else { "" };
    join_bits(&[
        &milestone.state,
        &milestone.owner,
        &day_text(milestone.due_at),
        overdue,
    ])
}

pub fn graph_task_row(task: &GraphTask) -> Row {
    Row {
        id: task.id.clone(),
        title: task.title.clone(),
        sub: join_bits(&[&task.state, &task.assignee_user_id]),
    }
}

pub fn graph_package_row(package: &GraphPackage) -> Row {
    Row {
        id: package.milestone.id.clone(),
        title: format!("{} {}", package.wbs, package.milestone.title),
        sub: join_bits(&[
            &package.milestone.state,
            &package.milestone.owner,
            &day_text(package.milestone.due_at),
            &format!("{} tasks", package.tasks.len()),
        ]),
    }
}

pub fn graph_package_rows(graph: &ProjectGraph) -> Vec<Row> {
    graph.packages.iter().map(graph_package_row).collect()
}

pub fn find_graph_package<'a>(graph: &'a ProjectGraph, id: &str) -> Option<&'a GraphPackage> {
    graph
        .packages
        .iter()
        .find(|package| package.milestone.id == id)
}

pub fn pick_graph_package(graph: &ProjectGraph, id: &str) -> Pick {
    match find_graph_package(graph, id) {
        Some(package) => Pick::Show(package.milestone.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn graph_cost_line(costs: &[(String, i64)]) -> String {
    costs
        .iter()
        .map(|(currency, amount)| format!("{currency} {amount}"))
        .collect::<Vec<String>>()
        .join(" · ")
}

pub fn graph_totals_line(graph: &ProjectGraph) -> String {
    let minutes = format!("{} approved minutes", graph.totals.approved_minutes);
    if graph.can_read_costs {
        join_bits(&[&minutes, &graph_cost_line(&graph.totals.cost_by_currency)])
    } else {
        minutes
    }
}

pub fn actuals_work_log_totals_line(page: &WorkLogPage) -> String {
    let minutes = page
        .items
        .iter()
        .filter(|log| log.state == "approved")
        .fold(0_i64, |total, log| total.saturating_add(log.minutes));
    format!("{minutes} approved minutes")
}

pub fn actuals_cost_totals_line(page: &CostAllocationPage) -> String {
    let mut totals: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    for alloc in &page.items {
        if alloc.state != "approved" || alloc.journal_status != "posted" {
            continue;
        }
        let Some(minor) = amount_minor_of(&alloc.amount) else {
            continue;
        };
        let entry = totals.entry(alloc.currency.clone()).or_insert(0);
        *entry = entry.saturating_add(minor);
    }
    let costs: Vec<(String, i64)> = totals.into_iter().collect();
    join_bits(&["Approved costs", &graph_cost_line(&costs)])
}

pub fn graph_cost_locked(graph: &ProjectGraph) -> bool {
    !graph.can_read_costs
}

pub fn graph_visible_actuals(graph: &ProjectGraph) -> Vec<&GraphActual> {
    graph
        .actuals
        .iter()
        .filter(|actual| graph.can_read_costs || actual.source_kind != "cost_allocation")
        .collect()
}

pub fn graph_actual_row(actual: &GraphActual) -> Row {
    let detail = match actual.source_kind.as_str() {
        "cost_allocation" => join_bits(&[
            &actual.currency.clone().unwrap_or_default(),
            &actual
                .amount_minor
                .map(|found| found.to_string())
                .unwrap_or_default(),
        ]),
        _ => actual
            .minutes
            .map(|found| format!("{found} minutes"))
            .unwrap_or_default(),
    };
    Row {
        id: actual.id.clone(),
        title: if actual.source_kind == "work_log" {
            "Work log".to_owned()
        } else {
            "Cost allocation".to_owned()
        },
        sub: join_bits(&[&detail, &actual.source_state]),
    }
}

pub fn graph_edge_label(kind: &str) -> &'static str {
    match kind {
        "contains" => "contains",
        "requires" => "requires",
        "task" => "includes task",
        _ => "links to",
    }
}

fn graph_edge_name(graph: &ProjectGraph, id: &str) -> String {
    if let Some(package) = find_graph_package(graph, id) {
        return package.milestone.title.clone();
    }
    graph
        .tasks
        .iter()
        .find(|task| task.id == id)
        .map(|task| task.title.clone())
        .unwrap_or_else(|| id.to_owned())
}

pub fn graph_edge_rows(graph: &ProjectGraph) -> Vec<Row> {
    graph
        .edges
        .iter()
        .enumerate()
        .map(|(index, edge)| Row {
            id: format!("{}:{}:{}:{}", edge.kind, edge.from, edge.to, index),
            title: format!(
                "{} {} {}",
                graph_edge_name(graph, &edge.from),
                graph_edge_label(&edge.kind),
                graph_edge_name(graph, &edge.to)
            ),
            sub: edge.kind.clone(),
        })
        .collect()
}

fn wbs_detail(wbs: &Wbs) -> Element {
    rsx! {
        {project_detail(&wbs.project)}
        div { class: "proj-rows",
            for milestone in wbs.milestones.clone() {
                div { class: "proj-row", key: "{milestone.id}",
                    span {
                        span { class: "proj-row-title", "{milestone.title}" }
                        span { class: "proj-row-sub", "{wbs_milestone_sub(&milestone)}" }
                        if !milestone.depends_on.is_empty() {
                            span { class: "proj-row-sub", "Depends on {milestone.depends_on.join(\", \")}" }
                        }
                        if !milestone.blocked_by.is_empty() {
                            span { class: "proj-row-sub", "Blocked by {milestone.blocked_by.join(\", \")}" }
                        }
                    }
                }
            }
        }
    }
}

fn graph_detail(slug: &str, graph: &ProjectGraph) -> Element {
    let totals = graph_totals_line(graph);
    let visible = graph_visible_actuals(graph);
    rsx! {
        {project_detail(&graph.project)}
        p { class: "proj-muted", "{totals}" }
        if !graph.is_project_owner {
            p { class: "proj-muted", "Member view" }
        }
        if graph_cost_locked(graph) {
            p { class: "proj-muted", role: "status", "{COST_LOCKED_TEXT}" }
        }
        div { class: "proj-rows", aria_label: "Work packages",
            for package in graph.packages.clone() {
                div { class: "proj-row", key: "{package.milestone.id}",
                    span {
                        span { class: "proj-row-title",
                            if let Some(href) = &graph_package_href(slug, graph, &graph.project.id, &package.milestone.id) {
                                a { href: "{href}", "{package.wbs} {package.milestone.title}" }
                            }
                            if graph_package_href(slug, graph, &graph.project.id, &package.milestone.id).is_none() {
                                "{package.wbs} {package.milestone.title}"
                            }
                        }
                        span { class: "proj-row-sub", "{wbs_milestone_sub(&package.milestone)}" }
                        if !package.milestone.depends_on.is_empty() {
                            span { class: "proj-row-sub", "Depends on {package.milestone.depends_on.join(\", \")}" }
                        }
                        span { class: "proj-row-sub", "{package.approved_minutes} approved minutes" }
                        if graph.can_read_costs {
                            span { class: "proj-row-sub", "{graph_cost_line(&package.cost_by_currency)}" }
                        }
                    }
                }
                for task in package.tasks.clone() {
                    div { class: "proj-row", key: "task-{task.id}",
                        span {
                            span { class: "proj-row-title",
                                if let Some(href) = &graph_task_href(slug, graph, &graph.project.id, &task.id) {
                                    a { href: "{href}", "{task.title}" }
                                }
                                if graph_task_href(slug, graph, &graph.project.id, &task.id).is_none() {
                                    "{task.title}"
                                }
                            }
                            span { class: "proj-row-sub", "{graph_task_row(&task).sub}" }
                        }
                    }
                }
            }
        }
        if !graph.unassigned_tasks.is_empty() {
            h3 { class: "proj-h3", "Unassigned tasks" }
            div { class: "proj-rows",
                for task in graph.unassigned_tasks.clone() {
                    div { class: "proj-row", key: "unassigned-{task.id}",
                        span {
                            span { class: "proj-row-title",
                                if let Some(href) = &graph_task_href(slug, graph, &graph.project.id, &task.id) {
                                    a { href: "{href}", "{task.title}" }
                                }
                                if graph_task_href(slug, graph, &graph.project.id, &task.id).is_none() {
                                    "{task.title}"
                                }
                            }
                            span { class: "proj-row-sub", "{graph_task_row(&task).sub}" }
                        }
                    }
                }
            }
        }
        if !visible.is_empty() {
            h3 { class: "proj-h3", "Actuals" }
            div { class: "proj-rows",
                for actual in visible {
                    div { class: "proj-row", key: "actual-{actual.id}",
                        span {
                            span { class: "proj-row-title",
                                if let Some(href) = &graph_actual_href(slug, graph, &graph.project.id, &actual.id) {
                                    a { href: "{href}", "{graph_actual_row(actual).title}" }
                                }
                                if graph_actual_href(slug, graph, &graph.project.id, &actual.id).is_none() {
                                    "{graph_actual_row(actual).title}"
                                }
                            }
                            span { class: "proj-row-sub", "{graph_actual_row(actual).sub}" }
                        }
                    }
                }
            }
        }
        if !graph.edges.is_empty() {
            h3 { class: "proj-h3", "Links" }
            div { class: "proj-rows",
                for row in graph_edge_rows(graph) {
                    div { class: "proj-row", key: "{row.id}",
                        span {
                            span { class: "proj-row-title", "{row.title}" }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct EditorPort(Arc<dyn ProjectsPort>);

impl PartialEq for EditorPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn ProjectEditorPanel(
    port: EditorPort,
    project: Project,
    members: Vec<String>,
    members_ready: bool,
    on_saved: Callback<Option<SaveReceipt>>,
) -> Element {
    ProjectEditor(port.0, project, members, members_ready, on_saved)
}

#[allow(non_snake_case)]
fn ProjectEditor(
    port: Arc<dyn ProjectsPort>,
    project: Project,
    members: Vec<String>,
    members_ready: bool,
    on_saved: Callback<Option<SaveReceipt>>,
) -> Element {
    let seed_title = project.title.clone();
    let seed_description = project.description.clone();
    let seed_members = members.join(", ");
    let prior_owner = project.owner.clone();
    let mut title = use_signal(|| seed_title.clone());
    let mut description = use_signal(|| seed_description.clone());
    let mut members_text = use_signal(|| seed_members.clone());
    let mut intent = use_signal(|| None::<SaveProject>);
    let mut readback_intent = use_signal(|| None::<(SaveReceipt, SaveProject)>);
    let mut held_port = use_signal(|| None::<Arc<dyn ProjectsPort>>);
    let mut validation = use_signal(|| None::<String>);
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
        let held_stamp = held_port.read().clone().map(|held| held.scope_stamp());
        if held_stale(held_stamp, &port.scope_stamp()) {
            intent.set(None);
            readback_intent.set(None);
            held_port.set(None);
            validation.set(None);
        }
    }
    let submit = use_resource(move || {
        let now = bound.read().scope_stamp();
        let held = held_port.read().clone();
        let stale = held_stale(held.as_ref().map(|held| held.scope_stamp()), &now);
        let p = if stale {
            bound.read().clone()
        } else {
            held.unwrap_or_else(|| bound.read().clone())
        };
        let stamp = p.scope_stamp();
        async move {
            match intent.read().clone() {
                Some(draft) if !stale => {
                    let outcome = match p.save_project(&draft).await {
                        Ok(done) => Ok(Some(done)),
                        Err(error) => save_resumed_outcome(&p, &draft, error).await,
                    };
                    stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                }
                _ => Ok(None),
            }
        }
    });
    let readback = use_resource(move || {
        let now = bound.read().scope_stamp();
        let held = held_port.read().clone();
        let stale = held_stale(held.as_ref().map(|held| held.scope_stamp()), &now);
        let p = if stale {
            bound.read().clone()
        } else {
            held.unwrap_or_else(|| bound.read().clone())
        };
        let stamp = p.scope_stamp();
        let prior = prior_owner.clone();
        async move {
            match readback_intent.read().clone() {
                Some((done, draft)) if !stale => {
                    let page = p.list_members(&done.id).await.ok();
                    let found = p.get_project(&done.id).await.ok().flatten();
                    let outcome = Ok(Some(page.as_ref().and_then(|page| {
                        member_roster_readback_line(
                            &done,
                            &draft,
                            Some(prior.as_str()),
                            found.as_ref(),
                            page,
                        )
                    })));
                    stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                }
                _ => Ok(None),
            }
        }
    });
    use_effect(move || {
        let want = match ((*submit.read()).as_ref(), intent.read().clone()) {
            (Some(Ok(Some(done))), Some(held)) => save_readback_intent(&held, done),
            _ => None,
        };
        if readback_intent.read().as_ref() != want.as_ref() {
            let mut current = readback_intent;
            current.set(want);
            let mut r = readback;
            r.restart();
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) =
        match ((*got_submit).as_ref(), intent.read().clone()) {
            (Some(Ok(Some(done))), Some(held)) if save_receipt_matches(&held, done) => {
                (Some(done.clone()), None)
            }
            (Some(Ok(Some(_))), Some(_)) => (None, Some(receipt_mismatch_error())),
            (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        };
    let got_readback = readback.read();
    let saved_members_line =
        match ((*got_readback).as_ref(), receipt.as_ref(), intent.read().clone()) {
            (Some(Ok(Some(line))), Some(done), Some(held))
                if save_readback_intent(&held, done).as_ref()
                    == readback_intent.read().as_ref() =>
            {
                line.clone()
            }
            _ => None,
        };
    let submitting = intent.read().is_some() && receipt.is_none() && submit_error.is_none();
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let members_now = members_text.read().clone();
    let validation_now = validation.read().clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let saved_receipt = receipt.clone();
    let reload_stamp = bound.read().scope_stamp();
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        readback_intent.set(None);
        held_port.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        let mut r = readback;
        r.restart();
        let saved = if detail_reload_bind_ok(&reload_stamp, &bound.read().scope_stamp()) {
            saved_receipt.clone()
        } else {
            None
        };
        on_saved.call(saved);
    });
    let project_id = project.id.clone();
    let save_id = project_id.clone();
    let expected_version = project.version;
    let frozen = project_frozen(&project.state);
    let held_now = held_after(intent.read().is_some(), submit_error.as_ref());
    let held_scope = port.clone();
    let save_blocked =
        submitting || held_now || !members_ready || receipt.is_some() || frozen;
    rsx! {
        div { class: "proj-editor", aria_label: "Edit project",
            h3 { class: "proj-h3", "Edit project" }
            p { class: "proj-muted", "Version {expected_version} · Changes save the title, brief and complete member list." }
            if !members_ready {
                p { class: "proj-muted", role: "status", "Saving is available once the member list has loaded." }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Reopen it before saving changes." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Project saved" }
                    p { class: "proj-muted", "Project {done.id} is now version {done.version}. Reload to review the updated record." }
                    if let Some(line) = &saved_members_line {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload project"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload project"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "proj-title-{project_id}", "Title" }
                input {
                    id: "proj-title-{project_id}",
                    class: "proj-input",
                    value: "{title_now}",
                    disabled: save_blocked,
                    oninput: move |event| title.set(event.value()),
                }
                label { class: "proj-label", r#for: "proj-desc-{project_id}", "Brief" }
                textarea {
                    id: "proj-desc-{project_id}",
                    class: "proj-input",
                    value: "{description_now}",
                    disabled: save_blocked,
                    oninput: move |event| description.set(event.value()),
                }
                label { class: "proj-label", r#for: "proj-members-{project_id}", "Members (user ids, comma separated)" }
                textarea {
                    id: "proj-members-{project_id}",
                    class: "proj-input",
                    value: "{members_now}",
                    disabled: save_blocked,
                    oninput: move |event| members_text.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: save_blocked,
                    onclick: move |_| {
                        if held_now {
                            return;
                        }
                        match save_draft(
                            &save_id,
                            &title.read().clone(),
                            &description.read().clone(),
                            &members_text.read().clone(),
                            expected_version,
                        ) {
                            Ok(draft) => {
                                validation.set(None);
                                readback_intent.set(None);
                                held_port.set(Some(held_scope.clone()));
                                intent.set(Some(draft));
                                let mut s = submit;
                                s.restart();
                            }
                            Err(message) => {
                                intent.set(None);
                                readback_intent.set(None);
                                held_port.set(None);
                                validation.set(Some(message));
                            }
                        }
                    },
                    if submitting { "Saving…" } else { "Save project" }
                }
            }
        }
    }
}

#[component]
fn ProjectCreatePanel(port: EditorPort, on_saved: Callback<String>) -> Element {
    ProjectCreate(port.0, on_saved)
}

#[allow(non_snake_case)]
fn ProjectCreate(port: Arc<dyn ProjectsPort>, on_saved: Callback<String>) -> Element {
    let mut title = use_signal(String::new);
    let mut description = use_signal(String::new);
    let mut members_text = use_signal(String::new);
    let mut intent = use_signal(|| None::<SaveProject>);
    let mut readback_intent = use_signal(|| None::<(SaveReceipt, SaveProject)>);
    let mut held_port = use_signal(|| None::<Arc<dyn ProjectsPort>>);
    let mut validation = use_signal(|| None::<String>);
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
        let held_stamp = held_port.read().clone().map(|held| held.scope_stamp());
        if held_stale(held_stamp, &port.scope_stamp()) {
            intent.set(None);
            readback_intent.set(None);
            held_port.set(None);
            validation.set(None);
        }
    }
    let submit = use_resource(move || {
        let now = bound.read().scope_stamp();
        let held = held_port.read().clone();
        let stale = held_stale(held.as_ref().map(|held| held.scope_stamp()), &now);
        let p = if stale {
            bound.read().clone()
        } else {
            held.unwrap_or_else(|| bound.read().clone())
        };
        let stamp = p.scope_stamp();
        async move {
            match intent.read().clone() {
                Some(draft) if !stale => {
                    let outcome = match p.save_project(&draft).await {
                        Ok(done) => Ok(Some(done)),
                        Err(error) => save_resumed_outcome(&p, &draft, error).await,
                    };
                    stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                }
                _ => Ok(None),
            }
        }
    });
    let readback = use_resource(move || {
        let now = bound.read().scope_stamp();
        let held = held_port.read().clone();
        let stale = held_stale(held.as_ref().map(|held| held.scope_stamp()), &now);
        let p = if stale {
            bound.read().clone()
        } else {
            held.unwrap_or_else(|| bound.read().clone())
        };
        let stamp = p.scope_stamp();
        async move {
            match readback_intent.read().clone() {
                Some((done, draft)) if !stale => {
                    let page = p.list_members(&done.id).await.ok();
                    let found = p.get_project(&done.id).await.ok().flatten();
                    let outcome = Ok(Some(page.as_ref().and_then(|page| {
                        member_roster_readback_line(&done, &draft, None, found.as_ref(), page)
                    })));
                    stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                }
                _ => Ok(None),
            }
        }
    });
    use_effect(move || {
        let want = match ((*submit.read()).as_ref(), intent.read().clone()) {
            (Some(Ok(Some(done))), Some(held)) => save_readback_intent(&held, done),
            _ => None,
        };
        if readback_intent.read().as_ref() != want.as_ref() {
            let mut current = readback_intent;
            current.set(want);
            let mut r = readback;
            r.restart();
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) =
        match ((*got_submit).as_ref(), intent.read().clone()) {
            (Some(Ok(Some(done))), Some(held)) if save_receipt_matches(&held, done) => {
                (Some(done.clone()), None)
            }
            (Some(Ok(Some(_))), Some(_)) => (None, Some(receipt_mismatch_error())),
            (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        };
    let got_readback = readback.read();
    let saved_members_line =
        match ((*got_readback).as_ref(), receipt.as_ref(), intent.read().clone()) {
            (Some(Ok(Some(line))), Some(done), Some(held))
                if save_readback_intent(&held, done).as_ref()
                    == readback_intent.read().as_ref() =>
            {
                line.clone()
            }
            _ => None,
        };
    let submitting = save_pending(
        intent.read().is_some(),
        receipt.is_some(),
        submit_error.is_some(),
    );
    let held = held_after(intent.read().is_some(), submit_error.as_ref());
    let held_now = held;
    let held_scope = port.clone();
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let members_now = members_text.read().clone();
    let validation_now = validation.read().clone();
    let error_field = validation_now.as_deref().and_then(save_field_error);
    let title_bad = error_field == Some("title");
    let brief_bad = error_field == Some("brief");
    let members_bad = error_field == Some("members");
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let has_receipt = receipt.is_some();
    let created_id = match (intent.read().clone(), &receipt) {
        (Some(held), Some(done)) => create_receipt_project_id(&held, done),
        _ => None,
    };
    let reload_stamp = bound.read().scope_stamp();
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        readback_intent.set(None);
        held_port.set(None);
        validation.set(None);
        if create_clears_on_reload(has_receipt) {
            title.set(String::new());
            description.set(String::new());
            members_text.set(String::new());
        }
        let mut s = submit;
        s.restart();
        let mut r = readback;
        r.restart();
        let created = if detail_reload_bind_ok(&reload_stamp, &bound.read().scope_stamp()) {
            created_id.clone()
        } else {
            None
        };
        on_saved.call(created.unwrap_or_default());
    });
    let fields_blocked = submitting || held || receipt.is_some();
    rsx! {
        div { class: "proj-editor", aria_label: "New project",
            h3 { class: "proj-h3", "New project" }
            p { class: "proj-muted", "You own the new project. The server re-checks sign-in, write permission and purchase admission, and every member must be active staff." }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Project created" }
                    p { class: "proj-muted", "Project {done.id} is now version {done.version}. Reload to review projects." }
                    if let Some(line) = &saved_members_line {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload projects"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload projects"
                }
            }
            if let Some(message) = &validation_now {
                p { id: "proj-new-error", class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "proj-new-title", "Title" }
                input {
                    id: "proj-new-title",
                    class: "proj-input",
                    value: "{title_now}",
                    disabled: fields_blocked,
                    aria_invalid: if title_bad { "true" } else { "false" },
                    aria_describedby: if title_bad { "proj-new-error" } else { "" },
                    oninput: move |event| { title.set(event.value()); validation.set(None); },
                }
                label { class: "proj-label", r#for: "proj-new-desc", "Brief" }
                textarea {
                    id: "proj-new-desc",
                    class: "proj-input",
                    value: "{description_now}",
                    disabled: fields_blocked,
                    aria_invalid: if brief_bad { "true" } else { "false" },
                    aria_describedby: if brief_bad { "proj-new-error" } else { "" },
                    oninput: move |event| { description.set(event.value()); validation.set(None); },
                }
                label { class: "proj-label", r#for: "proj-new-members", "Members (user ids, comma separated)" }
                textarea {
                    id: "proj-new-members",
                    class: "proj-input",
                    value: "{members_now}",
                    disabled: fields_blocked,
                    aria_invalid: if members_bad { "true" } else { "false" },
                    aria_describedby: if members_bad { "proj-new-error" } else { "" },
                    oninput: move |event| { members_text.set(event.value()); validation.set(None); },
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if held_now {
                            return;
                        }
                        match create_project_draft(
                            &title.read().clone(),
                            &description.read().clone(),
                            &members_text.read().clone(),
                        ) {
                            Ok(draft) => {
                                validation.set(None);
                                readback_intent.set(None);
                                held_port.set(Some(held_scope.clone()));
                                intent.set(Some(draft));
                                let mut s = submit;
                                s.restart();
                            }
                            Err(message) => {
                                intent.set(None);
                                readback_intent.set(None);
                                held_port.set(None);
                                validation.set(Some(message));
                            }
                        }
                    },
                    if submitting { "Creating…" } else { "Create project" }
                }
            }
        }
    }
}

#[component]
fn MilestoneTransitionPanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    milestone: Milestone,
    on_saved: Callback<()>,
) -> Element {
    MilestoneTransition(port.0, project_id, project_state, milestone, on_saved)
}

#[allow(non_snake_case)]
fn MilestoneTransition(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    milestone: Milestone,
    on_saved: Callback<()>,
) -> Element {
    let actions = milestone_actions_for(&milestone);
    let seed_action = actions
        .first()
        .map(|seen| seen.to_string())
        .unwrap_or_default();
    let mut action = use_signal(|| seed_action.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<TransitionMilestone>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => p.transition_milestone(&draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let action_now = action.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let blocked_titles = milestone.blocked_by.join(", ");
    let blocked = !milestone.blocked_by.is_empty();
    let fields_blocked = submitting || held || receipt.is_some() || frozen;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let milestone_id = milestone.id.clone();
    let milestone_state = milestone.state.clone();
    let milestone_version = milestone.version;
    let draft_project = project_id.clone();
    let draft_milestone = milestone.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Transition milestone",
            h3 { class: "proj-h3", "Milestone transition" }
            p { class: "proj-muted", "State {milestone_state} · Version {milestone_version} · Only the project owner may transition this milestone. The server re-checks owner, version and prerequisites." }
            if actions.is_empty() {
                p { class: "proj-muted", role: "status", "No transition is available from this state." }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Reopen it before transitioning milestones." }
            }
            if blocked {
                p { class: "proj-muted", role: "status", "Blocked until complete: {blocked_titles}" }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Milestone transitioned" }
                    p { class: "proj-muted", "Milestone {done.id} is now {done.state} (version {done.version}). Reload to review the updated milestone." }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload milestones"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload milestones"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            if !actions.is_empty() {
                div { class: "proj-form",
                    span { class: "proj-label", "Transition" }
                    div { class: "proj-tabs", role: "group", aria_label: "Milestone transitions",
                        for act in actions.clone() {
                            button {
                                key: "{act}",
                                class: if action_now == act { "proj-tab proj-tab-active" } else { "proj-tab" },
                                aria_pressed: if action_now == act { "true" } else { "false" },
                                disabled: fields_blocked,
                                onclick: move |_| action.set(act.to_owned()),
                                "{action_label(act)}"
                            }
                        }
                    }
                    label { class: "proj-label", r#for: "mile-reason-{milestone_id}", "Reason" }
                    textarea {
                        id: "mile-reason-{milestone_id}",
                        class: "proj-input",
                        value: "{reason_now}",
                        disabled: fields_blocked,
                        oninput: move |event| reason.set(event.value()),
                    }
                    button {
                        class: "proj-btn",
                        type: "button",
                        disabled: fields_blocked,
                        onclick: move |_| {
                            if intent.read().is_some() {
                                let mut s = submit;
                                s.restart();
                                return;
                            }
                            match transition_nonce() {
                                Some(nonce) => {
                                    let key = transition_key(&nonce, milestone_version);
                                    match transition_draft(
                                        &draft_project,
                                        &draft_milestone,
                                        &action.read().clone(),
                                        &reason.read().clone(),
                                        &key,
                                    ) {
                                        Ok(draft) => {
                                            validation.set(None);
                                            intent.set(Some(draft));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        Err(message) => {
                                            validation.set(Some(message));
                                        }
                                    }
                                }
                                None => {
                                    validation.set(Some("Refresh the page and try again.".to_owned()));
                                }
                            }
                        },
                        if submitting { "Transitioning…" } else { "Transition milestone" }
                    }
                }
            }
        }
    }
}

#[component]
fn MilestoneCreatePanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    owner_id: Option<String>,
    members: Vec<String>,
    members_ready: bool,
    milestones: Vec<Milestone>,
    on_saved: Callback<()>,
) -> Element {
    MilestoneCreate(
        port.0,
        project_id,
        project_state,
        owner_id,
        members,
        members_ready,
        milestones,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn MilestoneCreate(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    owner_id: Option<String>,
    members: Vec<String>,
    members_ready: bool,
    milestones: Vec<Milestone>,
    on_saved: Callback<()>,
) -> Element {
    let options = owner_options(owner_id.as_deref(), &members);
    let parents = parent_options(&milestones, None);
    let prerequisites = dependency_options(&milestones, None);
    let seed_owner = options.first().cloned().unwrap_or_default();
    let mut title = use_signal(String::new);
    let mut description = use_signal(String::new);
    let mut due_date = use_signal(String::new);
    let mut owner = use_signal(|| seed_owner.clone());
    let mut parent_pick = use_signal(|| None::<String>);
    let mut ordinal_text = use_signal(|| "0".to_owned());
    let mut deps_pick = use_signal(Vec::<String>::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<(CreateMilestone, MilestonePlacement)>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(CreateReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let receipt = p.create_milestone_placed(&draft.0, &draft.1).await?;
                    let readback = match p.list_milestones(&draft.0.project_id).await {
                        Ok(page) => milestone_placed_readback_line(
                            &draft.0.project_id,
                            &receipt.id,
                            receipt.version,
                            1,
                            "planned",
                            &draft.0.title,
                            &draft.0.description,
                            &draft.0.owner_user_id,
                            &draft.0.due_at,
                            draft.1.parent_milestone_id.as_deref(),
                            draft.1.ordinal_position.unwrap_or(-1),
                            draft.1.depends_on_milestone_ids.as_deref().unwrap_or_default(),
                            &page,
                        ),
                        _ => None,
                    };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback_line, submit_error) =
        match ((*got_submit).as_ref(), intent.read().clone()) {
            (Some(Ok(Some((done, latest)))), Some(_)) => {
                (Some(done.clone()), latest.clone(), None)
            }
            (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
            _ => (None, None, None),
        };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = held_after(intent.read().is_some(), submit_error.as_ref());
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let due_now = due_date.read().clone();
    let owner_now = owner.read().clone();
    let parent_now = parent_pick.read().clone();
    let ordinal_now = ordinal_text.read().clone();
    let deps_now = deps_pick.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let fields_blocked =
        submitting || held || receipt.is_some() || !members_ready || options.is_empty() || frozen;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_project = project_id.clone();
    let draft_options = options.clone();
    let held_now = held;
    rsx! {
        div { class: "proj-editor", aria_label: "Add milestone",
            h3 { class: "proj-h3", "Add milestone" }
            p { class: "proj-muted", "Only the project owner may add milestones. The server re-checks owner, membership, project state and purchase admission." }
            if !members_ready {
                p { class: "proj-muted", role: "status", "Adding is available once the member list has loaded." }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Reopen it before adding milestones." }
            }
            if members_ready && options.is_empty() {
                p { class: "proj-muted", role: "status", "No member can own this milestone yet. Add project members first." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Milestone added" }
                    p { class: "proj-muted", "Milestone {done.id} was created (version {done.version}). Reload to review milestones." }
                    if let Some(line) = &readback_line {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload milestones"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload milestones"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "mile-new-title-{project_id}", "Title" }
                input {
                    id: "mile-new-title-{project_id}",
                    class: "proj-input",
                    value: "{title_now}",
                    disabled: fields_blocked,
                    oninput: move |event| title.set(event.value()),
                }
                label { class: "proj-label", r#for: "mile-new-desc-{project_id}", "Description" }
                textarea {
                    id: "mile-new-desc-{project_id}",
                    class: "proj-input",
                    value: "{description_now}",
                    disabled: fields_blocked,
                    oninput: move |event| description.set(event.value()),
                }
                label { class: "proj-label", r#for: "mile-new-due-{project_id}", "Due date" }
                input {
                    id: "mile-new-due-{project_id}",
                    r#type: "date",
                    class: "proj-input",
                    value: "{due_now}",
                    disabled: fields_blocked,
                    oninput: move |event| due_date.set(event.value()),
                }
                span { class: "proj-label", "Milestone owner" }
                div { class: "proj-tabs", role: "group", aria_label: "Milestone owners",
                    for opt in options.clone() {
                        button {
                            key: "{opt}",
                            class: if owner_now == opt { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if owner_now == opt { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| owner.set(opt.to_owned()),
                            "{opt}"
                        }
                    }
                }
                span { class: "proj-label", "Parent work package" }
                div { class: "proj-tabs", role: "group", aria_label: "Parent work packages",
                    button {
                        key: "top-level",
                        class: if parent_now.is_none() { "proj-tab proj-tab-active" } else { "proj-tab" },
                        aria_pressed: if parent_now.is_none() { "true" } else { "false" },
                        disabled: fields_blocked,
                        onclick: move |_| parent_pick.set(None),
                        "Top-level package"
                    }
                    for row in parents.clone() {
                        button {
                            key: "{row.id}",
                            class: if parent_now.as_ref() == Some(&row.id) { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if parent_now.as_ref() == Some(&row.id) { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| parent_pick.set(Some(row.id.clone())),
                            "{row.title}"
                        }
                    }
                }
                label { class: "proj-label", r#for: "mile-new-ordinal-{project_id}", "Order within its parent" }
                input {
                    id: "mile-new-ordinal-{project_id}",
                    class: "proj-input",
                    value: "{ordinal_now}",
                    disabled: fields_blocked,
                    oninput: move |event| ordinal_text.set(event.value()),
                }
                span { class: "proj-label", "Prerequisite milestones" }
                if prerequisites.is_empty() {
                    p { class: "proj-muted", "No other milestone can be a prerequisite yet." }
                }
                div { class: "proj-tabs", role: "group", aria_label: "Prerequisite milestones",
                    for row in prerequisites.clone() {
                        button {
                            key: "{row.id}",
                            class: if deps_now.iter().any(|seen| seen == &row.id) { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if deps_now.iter().any(|seen| seen == &row.id) { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| {
                                let mut picked = deps_pick.read().clone();
                                if let Some(at) = picked.iter().position(|seen| seen == &row.id) {
                                    picked.remove(at);
                                } else {
                                    picked.push(row.id.clone());
                                }
                                deps_pick.set(picked);
                            },
                            "{row.title} · {row.sub}"
                        }
                    }
                }
                label { class: "proj-label", r#for: "mile-new-reason-{project_id}", "Reason" }
                textarea {
                    id: "mile-new-reason-{project_id}",
                    class: "proj-input",
                    value: "{reason_now}",
                    disabled: fields_blocked,
                    oninput: move |event| reason.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if held_now {
                            return;
                        }
                        if !draft_options.iter().any(|seen| seen == &owner.read().clone()) {
                            validation.set(Some("Choose a milestone owner from the project members.".to_owned()));
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = create_key(&nonce);
                                match create_wbs_draft(
                                    &draft_project,
                                    &title.read().clone(),
                                    &description.read().clone(),
                                    &due_date.read().clone(),
                                    &owner.read().clone(),
                                    parent_pick.read().clone().as_deref(),
                                    &ordinal_text.read().clone(),
                                    &deps_pick.read().clone(),
                                    &reason.read().clone(),
                                    &key,
                                ) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Adding…" } else { "Add milestone" }
                }
            }
        }
    }
}

#[component]
fn MilestoneRevisePanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    owner_id: Option<String>,
    members: Vec<String>,
    members_ready: bool,
    milestone: Milestone,
    milestones: Vec<Milestone>,
    on_saved: Callback<()>,
) -> Element {
    MilestoneRevise(
        port.0,
        project_id,
        project_state,
        owner_id,
        members,
        members_ready,
        milestone,
        milestones,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn MilestoneRevise(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    owner_id: Option<String>,
    members: Vec<String>,
    members_ready: bool,
    milestone: Milestone,
    milestones: Vec<Milestone>,
    on_saved: Callback<()>,
) -> Element {
    let options = revise_options(owner_id.as_deref(), &members, &milestone.owner_user_id);
    let parents = parent_options(&milestones, Some(&milestone.id));
    let prerequisites = dependency_options(&milestones, Some(&milestone.id));
    let editable = matches!(milestone.state.as_str(), "planned" | "in_progress");
    let seed_title = milestone.title.clone();
    let seed_description = milestone.description.clone();
    let seed_due = if milestone.due_at > 0 {
        day_text(milestone.due_at)
    } else {
        String::new()
    };
    let seed_owner = milestone.owner_user_id.clone();
    let seed_deps = prerequisite_seed(&milestone, &milestones);
    let mut title = use_signal(|| seed_title.clone());
    let mut description = use_signal(|| seed_description.clone());
    let mut due_date = use_signal(|| seed_due.clone());
    let mut owner = use_signal(|| seed_owner.clone());
    let mut parent_pick = use_signal(|| None::<Option<String>>);
    let mut ordinal_text = use_signal(String::new);
    let mut deps_pick = use_signal(|| seed_deps.clone());
    let mut deps_touched = use_signal(|| false);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<(ReviseMilestone, MilestonePlacement)>);
    let mut validation = use_signal(|| None::<String>);
    let prior_milestone = milestone.clone();
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(ReviseReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        let held = prior_milestone.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let receipt = p.revise_milestone_placed(&draft.0, &draft.1).await?;
                    let placed = match p.list_milestones(&draft.0.project_id).await {
                        Ok(page) => {
                            let parent_milestone_id = if draft.1.parent_supplied {
                                draft.1.parent_milestone_id.clone()
                            } else {
                                held.parent_milestone_id.clone()
                            };
                            let ordinal_position =
                                draft.1.ordinal_position.unwrap_or(held.ordinal_position);
                            let depends_on_ids = draft
                                .1
                                .depends_on_milestone_ids
                                .clone()
                                .unwrap_or_else(|| held.depends_on_ids.clone());
                            milestone_placed_readback_line(
                                &draft.0.project_id,
                                &receipt.id,
                                receipt.version,
                                draft.0.expected_version.checked_add(1).unwrap_or(-1),
                                &held.state,
                                &draft.0.title,
                                &draft.0.description,
                                &draft.0.owner_user_id,
                                &draft.0.due_at,
                                parent_milestone_id.as_deref(),
                                ordinal_position,
                                &depends_on_ids,
                                &page,
                            )
                        }
                        _ => None,
                    };
                    let readback =
                        if draft.1.parent_supplied || draft.1.ordinal_position.is_some() {
                            let hierarchy = p
                                .get_project_graph(&draft.0.project_id)
                                .await
                                .ok()
                                .flatten();
                            let breakdown =
                                p.get_wbs(&draft.0.project_id).await.ok().flatten();
                            match (placed, hierarchy, breakdown) {
                                (Some(line), Some(graph), Some(wbs)) => {
                                    let expected_parent = if draft.1.parent_supplied {
                                        Some(draft.1.parent_milestone_id.as_deref())
                                    } else {
                                        None
                                    };
                                    match milestone_move_readback_line(
                                        &draft.0.project_id,
                                        &receipt.id,
                                        receipt.version,
                                        &held.state,
                                        expected_parent,
                                        &graph,
                                        &wbs,
                                    ) {
                                        Some(move_line) => {
                                            Some(format!("{line} {move_line}"))
                                        }
                                        None => None,
                                    }
                                }
                                _ => None,
                            }
                        } else {
                            placed
                        };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback_line, submit_error) =
        match ((*got_submit).as_ref(), intent.read().clone()) {
            (Some(Ok(Some((done, latest)))), Some(_)) => {
                (Some(done.clone()), latest.clone(), None)
            }
            (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
            _ => (None, None, None),
        };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = held_after(intent.read().is_some(), submit_error.as_ref());
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let due_now = due_date.read().clone();
    let owner_now = owner.read().clone();
    let parent_now = parent_pick.read().clone();
    let ordinal_now = ordinal_text.read().clone();
    let deps_now = deps_pick.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let fields_blocked = submitting
        || held
        || receipt.is_some()
        || !members_ready
        || options.is_empty()
        || !editable
        || frozen;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let milestone_id = milestone.id.clone();
    let milestone_state = milestone.state.clone();
    let milestone_version = milestone.version;
    let draft_project = project_id.clone();
    let draft_milestone = milestone.clone();
    let draft_options = options.clone();
    let held_now = held;
    rsx! {
        div { class: "proj-editor", aria_label: "Edit milestone",
            h3 { class: "proj-h3", "Edit milestone" }
            p { class: "proj-muted", "State {milestone_state} · Version {milestone_version} · Only the project owner may edit or reassign this milestone. The server re-checks owner, membership, version, project state and purchase admission. Changing the due date sets it to midnight UTC." }
            if !editable {
                p { class: "proj-muted", role: "status", "This milestone is {milestone_state}. Reopen it before editing its details or reassigning it." }
            }
            if !members_ready {
                p { class: "proj-muted", role: "status", "Editing is available once the member list has loaded." }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Reopen it before editing milestones." }
            }
            if members_ready && options.is_empty() {
                p { class: "proj-muted", role: "status", "No member can own this milestone yet. Add project members first." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Milestone updated" }
                    p { class: "proj-muted", "Milestone {done.id} is now version {done.version}. Reload to review the updated milestone." }
                    if let Some(line) = &readback_line {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload milestones"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload milestones"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            if editable {
                div { class: "proj-form",
                    label { class: "proj-label", r#for: "mile-revise-title-{milestone_id}", "Title" }
                    input {
                        id: "mile-revise-title-{milestone_id}",
                        class: "proj-input",
                        value: "{title_now}",
                        disabled: fields_blocked,
                        oninput: move |event| title.set(event.value()),
                    }
                    label { class: "proj-label", r#for: "mile-revise-desc-{milestone_id}", "Description" }
                    textarea {
                        id: "mile-revise-desc-{milestone_id}",
                        class: "proj-input",
                        value: "{description_now}",
                        disabled: fields_blocked,
                        oninput: move |event| description.set(event.value()),
                    }
                    label { class: "proj-label", r#for: "mile-revise-due-{milestone_id}", "Due date" }
                    input {
                        id: "mile-revise-due-{milestone_id}",
                        r#type: "date",
                        class: "proj-input",
                        value: "{due_now}",
                        disabled: fields_blocked,
                        oninput: move |event| due_date.set(event.value()),
                    }
                    span { class: "proj-label", "Milestone owner" }
                    div { class: "proj-tabs", role: "group", aria_label: "Milestone owners",
                        for opt in options.clone() {
                            button {
                                key: "{opt}",
                                class: if owner_now == opt { "proj-tab proj-tab-active" } else { "proj-tab" },
                                aria_pressed: if owner_now == opt { "true" } else { "false" },
                                disabled: fields_blocked,
                                onclick: move |_| owner.set(opt.to_owned()),
                                "{opt}"
                            }
                        }
                    }
                    span { class: "proj-label", "Parent work package" }
                    div { class: "proj-tabs", role: "group", aria_label: "Parent work packages",
                        button {
                            key: "keep-parent",
                            class: if parent_now.is_none() { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if parent_now.is_none() { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| parent_pick.set(None),
                            "Keep current parent"
                        }
                        button {
                            key: "top-level",
                            class: if parent_now == Some(None) { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if parent_now == Some(None) { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| parent_pick.set(Some(None)),
                            "Top-level package"
                        }
                        for row in parents.clone() {
                            button {
                                key: "{row.id}",
                                class: if parent_now == Some(Some(row.id.clone())) { "proj-tab proj-tab-active" } else { "proj-tab" },
                                aria_pressed: if parent_now == Some(Some(row.id.clone())) { "true" } else { "false" },
                                disabled: fields_blocked,
                                onclick: move |_| parent_pick.set(Some(Some(row.id.clone()))),
                                "{row.title}"
                            }
                        }
                    }
                    label { class: "proj-label", r#for: "mile-revise-ordinal-{milestone_id}", "Order within its parent" }
                    input {
                        id: "mile-revise-ordinal-{milestone_id}",
                        class: "proj-input",
                        placeholder: "Keep current order",
                        value: "{ordinal_now}",
                        disabled: fields_blocked,
                        oninput: move |event| ordinal_text.set(event.value()),
                    }
                    span { class: "proj-label", "Prerequisite milestones" }
                    p { class: "proj-muted", "Leave prerequisites untouched to keep the current set. Toggle any milestone to replace the set with your selection." }
                    if prerequisites.is_empty() {
                        p { class: "proj-muted", "No other milestone can be a prerequisite yet." }
                    }
                    div { class: "proj-tabs", role: "group", aria_label: "Prerequisite milestones",
                        for row in prerequisites.clone() {
                            button {
                                key: "{row.id}",
                                class: if deps_now.iter().any(|seen| seen == &row.id) { "proj-tab proj-tab-active" } else { "proj-tab" },
                                aria_pressed: if deps_now.iter().any(|seen| seen == &row.id) { "true" } else { "false" },
                                disabled: fields_blocked,
                                onclick: move |_| {
                                    let mut picked = deps_pick.read().clone();
                                    if let Some(at) = picked.iter().position(|seen| seen == &row.id) {
                                        picked.remove(at);
                                    } else {
                                        picked.push(row.id.clone());
                                    }
                                    deps_pick.set(picked);
                                    deps_touched.set(true);
                                },
                                "{row.title} · {row.sub}"
                            }
                        }
                    }
                    label { class: "proj-label", r#for: "mile-revise-reason-{milestone_id}", "Reason" }
                    textarea {
                        id: "mile-revise-reason-{milestone_id}",
                        class: "proj-input",
                        value: "{reason_now}",
                        disabled: fields_blocked,
                        oninput: move |event| reason.set(event.value()),
                    }
                    button {
                        class: "proj-btn",
                        type: "button",
                        disabled: fields_blocked,
                        onclick: move |_| {
                            if held_now {
                                return;
                            }
                            if !draft_options.iter().any(|seen| seen == &owner.read().clone()) {
                                validation.set(Some("Choose a milestone owner from the project members.".to_owned()));
                                return;
                            }
                            match transition_nonce() {
                                Some(nonce) => {
                                    let key = revise_key(&nonce, milestone_version);
                                    let parent_arg = parent_pick.read().clone();
                                    let deps_arg = if deps_touched.read().clone() {
                                        Some(deps_pick.read().clone())
                                    } else {
                                        None
                                    };
                                    match revise_wbs_draft(
                                        &draft_project,
                                        &draft_milestone,
                                        &title.read().clone(),
                                        &description.read().clone(),
                                        &due_date.read().clone(),
                                        &owner.read().clone(),
                                        parent_arg.as_ref().map(|parent| parent.as_deref()),
                                        &ordinal_text.read().clone(),
                                        deps_arg.as_deref(),
                                        &reason.read().clone(),
                                        &key,
                                    ) {
                                        Ok(draft) => {
                                            validation.set(None);
                                            intent.set(Some(draft));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        Err(message) => {
                                            validation.set(Some(message));
                                        }
                                    }
                                }
                                None => {
                                    validation.set(Some("Refresh the page and try again.".to_owned()));
                                }
                            }
                        },
                        if submitting { "Saving…" } else { "Save milestone" }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
#[component]
fn WorkLogSavePanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    logs: Vec<WorkLog>,
    on_saved: Callback<()>,
) -> Element {
    WorkLogSave(port.0, project_id, project_state, logs, on_saved)
}

#[allow(non_snake_case)]
fn WorkLogSave(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    logs: Vec<WorkLog>,
    on_saved: Callback<()>,
) -> Element {
    let mut work_date = use_signal(String::new);
    let mut minutes = use_signal(String::new);
    let mut intent = use_signal(|| None::<SaveWorkLog>);
    let mut intent_prior = use_signal(|| None::<WorkLog>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(crate::port::WorkLogReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let prior = intent_prior.read().clone();
                    let receipt = p.save_work_log(&draft).await?;
                    let readback = match p.list_work_logs(&draft.project_id).await {
                        Ok(page) => {
                            work_log_save_readback_line(&draft, &receipt, prior.as_ref(), &page)
                        }
                        _ => None,
                    };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let date_now = work_date.read().clone();
    let minutes_now = minutes.read().clone();
    let validation_now = validation.read().clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let fields_blocked = submitting || held || receipt.is_some() || frozen;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        intent_prior.set(None);
        validation.set(None);
        work_date.set(String::new());
        minutes.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let date_blocked = work_log_date_blocked(&logs, &date_now);
    let draft_project = project_id.clone();
    let draft_logs = logs.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Log time",
            h3 { class: "proj-h3", "Log time" }
            p { class: "proj-muted", "Your entry goes to the project owner for review. The server re-checks membership, project state, your staff engagement and the daily limit." }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Reopen it before logging time." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Time logged" }
                    p { class: "proj-muted", "Entry {done.id} is {done.state} (version {done.version}). Reload to review time entries." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload time entries"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload time entries"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "log-new-date-{project_id}", "Work date" }
                input {
                    id: "log-new-date-{project_id}",
                    r#type: "date",
                    class: "proj-input",
                    value: "{date_now}",
                    disabled: fields_blocked,
                    oninput: move |event| work_date.set(event.value()),
                }
                label { class: "proj-label", r#for: "log-new-minutes-{project_id}", "Minutes" }
                input {
                    id: "log-new-minutes-{project_id}",
                    r#type: "number",
                    min: "1",
                    max: "1440",
                    step: "1",
                    class: "proj-input",
                    value: "{minutes_now}",
                    disabled: fields_blocked,
                    oninput: move |event| minutes.set(event.value()),
                }
                if date_blocked {
                    p { class: "proj-muted", role: "status", "This project already has a time entry for that date." }
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked || date_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = work_log_key(&nonce);
                                match save_or_revise_work_log_draft(
                                    &draft_project,
                                    &draft_logs,
                                    &work_date.read().clone(),
                                    &minutes.read().clone(),
                                    &key,
                                ) {
                                    Ok((draft, prior)) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        intent_prior.set(prior);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Logging…" } else { "Log time" }
                }
            }
        }
    }
}

#[component]
fn WorkLogDecidePanel(
    port: EditorPort,
    project_id: String,
    log: WorkLog,
    on_saved: Callback<()>,
) -> Element {
    WorkLogDecide(port.0, project_id, log, on_saved)
}

#[allow(non_snake_case)]
fn WorkLogDecide(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    log: WorkLog,
    on_saved: Callback<()>,
) -> Element {
    let actions = log_actions(&log);
    let seed_action = actions
        .first()
        .map(|seen| seen.to_string())
        .unwrap_or_default();
    let mut action = use_signal(|| seed_action.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<DecideWorkLog>);
    let mut validation = use_signal(|| None::<String>);
    let prior_log = log.clone();
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(DecideReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        let prior = prior_log.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let receipt = p.decide_work_log(&draft).await?;
                    let readback = match p.list_work_logs(&draft.project_id).await {
                        Ok(page) => find_work_log(&page, &receipt.id).cloned(),
                        _ => None,
                    };
                    let totals_line = match &readback {
                        Some(found) if draft.action == "approve" => {
                            match p.get_project_graph(&draft.project_id).await {
                                Ok(Some(graph)) => work_log_totals_line(
                                    &draft.project_id,
                                    &prior,
                                    &receipt,
                                    found,
                                    &graph,
                                ),
                                _ => None,
                            }
                        }
                        _ => None,
                    };
                    Ok(Some((receipt, totals_line)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, totals_line, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let action_now = action.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let fields_blocked = submitting || held || receipt.is_some();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let log_id = log.id.clone();
    let log_version = log.version;
    let draft_project = project_id.clone();
    let draft_log = log.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Review time entry",
            h3 { class: "proj-h3", "Review time entry" }
            p { class: "proj-muted", "State {log.state} · Version {log_version} · Only the project owner may review submitted entries logged by others. The server re-checks owner, version and self-review." }
            if actions.is_empty() {
                p { class: "proj-muted", role: "status", "This entry cannot be reviewed from your access or its current state." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Time entry reviewed" }
                    p { class: "proj-muted", "Entry {done.id} is now {done.state} (version {done.version}). Reload to review time entries." }
                    if let Some(line) = &totals_line {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload time entries"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload time entries"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            if !actions.is_empty() {
                div { class: "proj-form",
                    span { class: "proj-label", "Decision" }
                    div { class: "proj-tabs", role: "group", aria_label: "Time entry decisions",
                        for act in actions.clone() {
                            button {
                                key: "{act}",
                                class: if action_now == act { "proj-tab proj-tab-active" } else { "proj-tab" },
                                aria_pressed: if action_now == act { "true" } else { "false" },
                                disabled: fields_blocked,
                                onclick: move |_| action.set(act.to_owned()),
                                "{decide_label(act)}"
                            }
                        }
                    }
                    label { class: "proj-label", r#for: "log-decide-reason-{log_id}", "Reason" }
                    textarea {
                        id: "log-decide-reason-{log_id}",
                        class: "proj-input",
                        value: "{reason_now}",
                        disabled: fields_blocked,
                        oninput: move |event| reason.set(event.value()),
                    }
                    button {
                        class: "proj-btn",
                        type: "button",
                        disabled: fields_blocked,
                        onclick: move |_| {
                            if intent.read().is_some() {
                                let mut s = submit;
                                s.restart();
                                return;
                            }
                            match transition_nonce() {
                                Some(nonce) => {
                                    let key = decide_key(&nonce, log_version);
                                    match decide_draft(
                                        &draft_project,
                                        &draft_log,
                                        &action.read().clone(),
                                        &reason.read().clone(),
                                        &key,
                                    ) {
                                        Ok(draft) => {
                                            validation.set(None);
                                            intent.set(Some(draft));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        Err(message) => {
                                            validation.set(Some(message));
                                        }
                                    }
                                }
                                None => {
                                    validation.set(Some("Refresh the page and try again.".to_owned()));
                                }
                            }
                        },
                        if submitting { "Reviewing…" } else { "Review entry" }
                    }
                }
            }
        }
    }
}

#[component]
fn CostDecidePanel(
    port: EditorPort,
    project_id: String,
    alloc: CostAllocation,
    on_saved: Callback<()>,
) -> Element {
    CostDecide(port.0, project_id, alloc, on_saved)
}

#[allow(non_snake_case)]
fn CostDecide(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    alloc: CostAllocation,
    on_saved: Callback<()>,
) -> Element {
    let actions = cost_actions(&alloc);
    let seed_action = actions
        .first()
        .map(|seen| seen.to_string())
        .unwrap_or_default();
    let mut action = use_signal(|| seed_action.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<DecideCost>);
    let mut validation = use_signal(|| None::<String>);
    let prior_alloc = alloc.clone();
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(DecideCostReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        let prior = prior_alloc.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let receipt = p.decide_cost(&draft).await?;
                    let readback = match p.list_cost_allocations(&draft.project_id).await {
                        Ok(page) => find_cost(&page, &receipt.id).cloned(),
                        _ => None,
                    };
                    let line = match &readback {
                        Some(found) => {
                            cost_decide_readback_line(&draft.project_id, &prior, &receipt, found)
                        }
                        _ => None,
                    };
                    Ok(Some((receipt, line)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback_line, submit_error) =
        match ((*got_submit).as_ref(), intent.read().clone()) {
            (Some(Ok(Some((done, latest)))), Some(_)) => {
                (Some(done.clone()), latest.clone(), None)
            }
            (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
            _ => (None, None, None),
        };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let action_now = action.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let fields_blocked = submitting || held || receipt.is_some();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let alloc_id = alloc.id.clone();
    let alloc_version = alloc.version;
    let alloc_state = alloc.state.clone();
    let draft_project = project_id.clone();
    let draft_alloc = alloc.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Review cost allocation",
            h3 { class: "proj-h3", "Review cost allocation" }
            p { class: "proj-muted", "State {alloc_state} · Version {alloc_version} · Only a finance reviewer who did not create this allocation may review a draft allocation. The server re-checks finance permission, version and self-review." }
            if actions.is_empty() {
                p { class: "proj-muted", role: "status", "This allocation cannot be reviewed from your access or its current state." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Cost allocation reviewed" }
                    p { class: "proj-muted", "Allocation {done.id} is now {done.state} (version {done.version}). Reload to review cost allocations." }
                    if let Some(line) = &readback_line {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload cost allocations"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload cost allocations"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            if !actions.is_empty() {
                div { class: "proj-form",
                    span { class: "proj-label", "Decision" }
                    div { class: "proj-tabs", role: "group", aria_label: "Cost allocation decisions",
                        for act in actions.clone() {
                            button {
                                key: "{act}",
                                class: if action_now == act { "proj-tab proj-tab-active" } else { "proj-tab" },
                                aria_pressed: if action_now == act { "true" } else { "false" },
                                disabled: fields_blocked,
                                onclick: move |_| action.set(act.to_owned()),
                                "{decide_label(act)}"
                            }
                        }
                    }
                    label { class: "proj-label", r#for: "cost-decide-reason-{alloc_id}", "Reason" }
                    textarea {
                        id: "cost-decide-reason-{alloc_id}",
                        class: "proj-input",
                        value: "{reason_now}",
                        disabled: fields_blocked,
                        oninput: move |event| reason.set(event.value()),
                    }
                    button {
                        class: "proj-btn",
                        type: "button",
                        disabled: fields_blocked,
                        onclick: move |_| {
                            if intent.read().is_some() {
                                let mut s = submit;
                                s.restart();
                                return;
                            }
                            match transition_nonce() {
                                Some(nonce) => {
                                    let key = cost_decide_key(&nonce, alloc_version);
                                    match cost_decide_draft(
                                        &draft_project,
                                        &draft_alloc,
                                        &action.read().clone(),
                                        &reason.read().clone(),
                                        &key,
                                    ) {
                                        Ok(draft) => {
                                            validation.set(None);
                                            intent.set(Some(draft));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        Err(message) => {
                                            validation.set(Some(message));
                                        }
                                    }
                                }
                                None => {
                                    validation.set(Some("Refresh the page and try again.".to_owned()));
                                }
                            }
                        },
                        if submitting { "Reviewing…" } else { "Review allocation" }
                    }
                }
            }
        }
    }
}

#[component]
fn CostCreatePanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    source: CostSource,
    on_saved: Callback<()>,
) -> Element {
    CostCreate(port.0, project_id, project_state, source, on_saved)
}

#[allow(non_snake_case)]
fn CostCreate(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    source: CostSource,
    on_saved: Callback<()>,
) -> Element {
    let mut amount = use_signal(|| source.remaining.clone());
    let mut intent = use_signal(|| None::<CreateCost>);
    let mut validation = use_signal(|| None::<String>);
    let prior_source = source.clone();
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(CreateCostReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        let prior = prior_source.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let receipt = p.create_cost_allocation(&draft).await?;
                    let readback = match (
                        p.list_cost_allocations(&draft.project_id).await,
                        p.list_cost_sources(&draft.project_id).await,
                    ) {
                        (Ok(allocs), Ok(sources)) => {
                            find_cost(&allocs, &receipt.id).and_then(|found| {
                                cost_commit_readback_line(
                                    &draft.project_id,
                                    None,
                                    Some(&prior),
                                    &draft,
                                    &receipt,
                                    found,
                                    find_cost_source(&sources, &draft.source_line_id),
                                )
                            })
                        }
                        _ => None,
                    };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let amount_now = amount.read().clone();
    let validation_now = validation.read().clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let allocatable = source_allocatable(&source);
    let fields_blocked = submitting || held || receipt.is_some() || frozen || !allocatable;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let seed_amount = source.remaining.clone();
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        amount.set(seed_amount.clone());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let source_id = source.source_line_id.clone();
    let draft_project = project_id.clone();
    let draft_source = source.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Allocate posted cost",
            h3 { class: "proj-h3", "Allocate posted cost" }
            p { class: "proj-muted", "Remaining {source.remaining} {source.currency} · The draft goes to a finance reviewer. The server re-checks finance permission, project state and the remaining balance." }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Reopen it before allocating costs." }
            }
            if !allocatable {
                p { class: "proj-muted", role: "status", "This expense line is fully allocated." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Cost allocated" }
                    p { class: "proj-muted", "Allocation {done.id} is {done.state} (version {done.version}). Reload to review cost allocations." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload cost allocations"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload cost allocations"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "cost-new-amount-{source_id}", "Amount ({source.currency})" }
                input {
                    id: "cost-new-amount-{source_id}",
                    class: "proj-input",
                    value: "{amount_now}",
                    disabled: fields_blocked,
                    oninput: move |event| amount.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = create_cost_key(&nonce);
                                match create_cost_draft(
                                    &draft_project,
                                    &draft_source,
                                    &amount.read().clone(),
                                    &key,
                                ) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Allocating…" } else { "Allocate cost" }
                }
            }
        }
    }
}

#[component]
fn CostRevisePanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    alloc: CostAllocation,
    on_saved: Callback<()>,
) -> Element {
    CostRevise(
        port.0,
        project_id,
        project_state,
        project_version,
        alloc,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn CostRevise(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    alloc: CostAllocation,
    on_saved: Callback<()>,
) -> Element {
    let mut amount = use_signal(|| {
        cost_revise_display_amount(&alloc).unwrap_or_else(|| alloc.amount.clone())
    });
    let mut intent = use_signal(|| None::<CreateCost>);
    let mut validation = use_signal(|| None::<String>);
    let prior_alloc = alloc.clone();
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(CreateCostReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        let prior = prior_alloc.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let receipt = p.create_cost_allocation(&draft).await?;
                    let readback = match (
                        p.list_cost_allocations(&draft.project_id).await,
                        p.list_cost_sources(&draft.project_id).await,
                    ) {
                        (Ok(allocs), Ok(sources)) => {
                            find_cost(&allocs, &receipt.id).and_then(|found| {
                                cost_commit_readback_line(
                                    &draft.project_id,
                                    Some(&prior),
                                    None,
                                    &draft,
                                    &receipt,
                                    found,
                                    find_cost_source(&sources, &draft.source_line_id),
                                )
                            })
                        }
                        _ => None,
                    };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let amount_now = amount.read().clone();
    let validation_now = validation.read().clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let display_line = cost_revise_display_line(&project_id, project_version, &alloc);
    let display_blocked = display_line.is_none();
    let fields_blocked = submitting || held || receipt.is_some() || frozen || display_blocked;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let seed_amount =
        cost_revise_display_amount(&alloc).unwrap_or_else(|| alloc.amount.clone());
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        amount.set(seed_amount.clone());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let alloc_id = alloc.id.clone();
    let draft_project = project_id.clone();
    let draft_alloc = alloc.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Revise cost allocation",
            h3 { class: "proj-h3", "Revise rejected allocation" }
            if let Some(line) = &display_line {
                p { class: "proj-muted", "{line}" }
            }
            if display_blocked {
                p { class: "proj-muted", role: "status", "Reload the cost allocation and try again." }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Reopen it before revising costs." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Cost allocation revised" }
                    p { class: "proj-muted", "Allocation {done.id} is {done.state} (version {done.version}). Reload to review cost allocations." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload cost allocations"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload cost allocations"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "cost-revise-amount-{alloc_id}", "Amount ({alloc.currency})" }
                input {
                    id: "cost-revise-amount-{alloc_id}",
                    class: "proj-input",
                    value: "{amount_now}",
                    disabled: fields_blocked,
                    oninput: move |event| amount.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = revise_cost_key(&nonce, draft_alloc.version);
                                match revise_cost_draft(
                                    &draft_project,
                                    &draft_alloc,
                                    &amount.read().clone(),
                                    &key,
                                ) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Revising…" } else { "Revise allocation" }
                }
            }
        }
    }
}

#[component]
fn WorkLogRevisePanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    log: WorkLog,
    on_saved: Callback<()>,
) -> Element {
    WorkLogRevise(port.0, project_id, project_state, log, on_saved)
}

#[allow(non_snake_case)]
fn WorkLogRevise(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    log: WorkLog,
    on_saved: Callback<()>,
) -> Element {
    let mut minutes = use_signal(|| log.minutes.to_string());
    let mut intent = use_signal(|| None::<SaveWorkLog>);
    let mut validation = use_signal(|| None::<String>);
    let prior_log = log.clone();
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(crate::port::WorkLogReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        let prior = prior_log.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let receipt = p.save_work_log(&draft).await?;
                    let readback = match p.list_work_logs(&draft.project_id).await {
                        Ok(page) => {
                            work_log_save_readback_line(&draft, &receipt, Some(&prior), &page)
                        }
                        _ => None,
                    };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let minutes_now = minutes.read().clone();
    let validation_now = validation.read().clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let fields_blocked = submitting || held || receipt.is_some() || frozen;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let log_id = log.id.clone();
    let draft_project = project_id.clone();
    let draft_log = log.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Revise time entry",
            h3 { class: "proj-h3", "Revise rejected entry" }
            p { class: "proj-muted", "Work date {log.work_date} · Version {log.version} · Only your own rejected entry can be revised. The server re-checks state, version and the daily limit." }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Reopen it before revising time." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Time entry revised" }
                    p { class: "proj-muted", "Entry {done.id} is {done.state} (version {done.version}). Reload to review time entries." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload time entries"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload time entries"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "log-revise-minutes-{log_id}", "Minutes" }
                input {
                    id: "log-revise-minutes-{log_id}",
                    class: "proj-input",
                    value: "{minutes_now}",
                    disabled: fields_blocked,
                    oninput: move |event| minutes.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = work_log_key(&nonce);
                                match revise_work_log_draft(
                                    &draft_project,
                                    &draft_log,
                                    &minutes.read().clone(),
                                    &key,
                                ) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Revising…" } else { "Revise entry" }
                }
            }
        }
    }
}

#[component]
fn ProjectTaskCreatePanel(
    port: EditorPort,
    allowed: bool,
    denied_reason: Option<String>,
    project_id: String,
    project_state: Option<String>,
    assignees: Vec<AssigneeOption>,
    initial_due_date: Option<String>,
    on_saved: Callback<()>,
) -> Element {
    ProjectTaskCreate(
        port.0,
        allowed,
        denied_reason,
        project_id,
        project_state,
        assignees,
        initial_due_date,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn ProjectTaskCreate(
    port: Arc<dyn ProjectsPort>,
    allowed: bool,
    denied_reason: Option<String>,
    project_id: String,
    project_state: Option<String>,
    assignees: Vec<AssigneeOption>,
    initial_due_date: Option<String>,
    on_saved: Callback<()>,
) -> Element {
    let options = assignees;
    let seed_assignee = assignee_seed(&options, None);
    let seed_due = initial_due_date.clone().unwrap_or_default();
    let mut title = use_signal(String::new);
    let mut description = use_signal(String::new);
    let mut due_date = use_signal(|| seed_due.clone());
    let mut start_approvers = use_signal(String::new);
    let mut completion_approvers = use_signal(String::new);
    let mut assignee = use_signal(|| seed_assignee.clone());
    let mut intent = use_signal(|| None::<CreateProjectTask>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_allowed = allowed;
    let submit: Resource<Result<Option<(CreateProjectTaskReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        async move {
            if !submit_allowed {
                return Ok(None);
            }
            match intent.read().clone() {
                Some(draft) => {
                    let receipt = p.create_project_task(&draft).await?;
                    let readback = match p.get_project_task(&receipt.id).await {
                        Ok(Some(detail)) => assignee_readback_line(
                            &receipt.id,
                            receipt.version,
                            &receipt.state,
                            &draft.assignee_user_id,
                            &detail,
                        ),
                        _ => None,
                    };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let due_now = due_date.read().clone();
    let start_now = start_approvers.read().clone();
    let completion_now = completion_approvers.read().clone();
    let assignee_now = assignee.read().clone();
    let validation_now = validation.read().clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let fields_blocked = submitting
        || held
        || receipt.is_some()
        || !allowed
        || options.is_empty()
        || frozen;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_project = project_id.clone();
    let draft_options = options.clone();
    let submit_reason = denied_reason.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Create a task",
            h3 { class: "proj-h3", "Create a task" }
            p { class: "proj-muted", "Assign work within this Project. The task keeps this Project as its source. The server re-checks sign-in, write permission, active staff for you and the assignee, and the project." }
            if let Some(reason) = &denied_reason {
                p { class: "proj-muted", role: "status", "{reason}" }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. New tasks are unavailable for this Project." }
            }
            if options.is_empty() {
                p { class: "proj-muted", role: "status", "No project member can own this task yet." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Task created" }
                    p { class: "proj-muted", "Task {done.id} was created ({done.state}, version {done.version}). Reload to review project tasks." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload project tasks"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload project tasks"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "task-new-title-{project_id}", "Title" }
                input {
                    id: "task-new-title-{project_id}",
                    class: "proj-input",
                    value: "{title_now}",
                    disabled: fields_blocked,
                    oninput: move |event| title.set(event.value()),
                }
                label { class: "proj-label", r#for: "task-new-desc-{project_id}", "Description" }
                textarea {
                    id: "task-new-desc-{project_id}",
                    class: "proj-input",
                    value: "{description_now}",
                    disabled: fields_blocked,
                    oninput: move |event| description.set(event.value()),
                }
                label { class: "proj-label", r#for: "task-new-due-{project_id}", "Due date (optional)" }
                input {
                    id: "task-new-due-{project_id}",
                    r#type: "date",
                    class: "proj-input",
                    value: "{due_now}",
                    disabled: fields_blocked,
                    oninput: move |event| due_date.set(event.value()),
                }
                label { class: "proj-label", r#for: "task-new-start-{project_id}", "Start approvers (optional)" }
                input {
                    id: "task-new-start-{project_id}",
                    class: "proj-input",
                    placeholder: "Member ids, comma-separated",
                    value: "{start_now}",
                    disabled: fields_blocked,
                    oninput: move |event| start_approvers.set(event.value()),
                }
                label { class: "proj-label", r#for: "task-new-completion-{project_id}", "Completion approvers (optional)" }
                input {
                    id: "task-new-completion-{project_id}",
                    class: "proj-input",
                    placeholder: "Member ids, comma-separated",
                    value: "{completion_now}",
                    disabled: fields_blocked,
                    oninput: move |event| completion_approvers.set(event.value()),
                }
                p { class: "proj-muted", "A task with approvers needs a due date and starts as a draft for review." }
                span { class: "proj-label", "Assignee" }
                div { class: "proj-tabs", role: "group", aria_label: "Task assignees",
                    for opt in options.clone() {
                        button {
                            key: "{opt.user_id}",
                            class: if assignee_now == opt.user_id { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if assignee_now == opt.user_id { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| assignee.set(opt.user_id.clone()),
                            "{opt.label}"
                        }
                    }
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if !allowed {
                            validation.set(Some(
                                submit_reason
                                    .clone()
                                    .unwrap_or_else(|| TASK_LOCKED_TEXT.to_owned()),
                            ));
                            return;
                        }
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        if !assignee_allowed(&draft_options, &assignee.read().clone()) {
                            validation.set(Some("Choose an assignee from the project members.".to_owned()));
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = create_project_task_key(&nonce);
                                match create_project_task_draft(
                                    &draft_project,
                                    &title.read().clone(),
                                    &description.read().clone(),
                                    &assignee.read().clone(),
                                    &due_date.read().clone(),
                                    &start_approvers.read().clone(),
                                    &completion_approvers.read().clone(),
                                    &key,
                                ) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Creating…" } else { "Create task" }
                }
            }
        }
    }
}

#[component]
fn TaskTransitionPanel(
    port: EditorPort,
    detail: ProjectTaskDetail,
    evidence_sets: Vec<AttachmentSet>,
    evidence_error: Option<ProjectsError>,
    on_retry_evidence: Callback<()>,
    on_saved: Callback<()>,
) -> Element {
    TaskTransition(
        port.0,
        detail,
        evidence_sets,
        evidence_error,
        on_retry_evidence,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn TaskTransition(
    port: Arc<dyn ProjectsPort>,
    detail: ProjectTaskDetail,
    evidence_sets: Vec<AttachmentSet>,
    evidence_error: Option<ProjectsError>,
    on_retry_evidence: Callback<()>,
    on_saved: Callback<()>,
) -> Element {
    let actions = task_transition_actions(&detail);
    let bindable_sets = evidence_options(&evidence_sets);
    let pending_evidence = evidence_pending(&evidence_sets);
    let seed_action = actions.first().copied().unwrap_or_default().to_owned();
    let seed_evidence = bindable_sets.first().map(|set| set.id.clone());
    let mut chosen = use_signal(|| seed_action);
    let mut chosen_evidence = use_signal(|| seed_evidence);
    let mut note = use_signal(String::new);
    let mut intent = use_signal(|| None::<TransitionProjectTask>);
    let mut validation = use_signal(|| None::<String>);
    let base = detail.clone();
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(ProjectTaskReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let decide = matches!(draft.action.as_str(), "approve" | "reject");
                    let receipt = p.transition_project_task(&draft).await?;
                    let readback = if decide {
                        match p.get_project_task(&receipt.id).await {
                            Ok(Some(detail)) => approval_readback_line(&receipt, &detail),
                            _ => None,
                        }
                    } else {
                        match p.get_project_task(&receipt.id).await {
                            Ok(Some(detail)) => match detail.task.project_id.as_deref() {
                                Some(project_id) => match p.get_project_graph(project_id).await {
                                    Ok(Some(graph)) => match p.get_wbs(project_id).await {
                                        Ok(Some(wbs)) => {
                                            let close =
                                                task_close_readback_line(&receipt, &detail, &graph);
                                            let reload =
                                                task_wbs_reload_line(&receipt, &detail, &graph, &wbs);
                                            match (close, reload) {
                                                (Some(close), Some(reload)) => {
                                                    Some(format!("{close} {reload}"))
                                                }
                                                _ => None,
                                            }
                                        }
                                        _ => None,
                                    },
                                    _ => None,
                                },
                                None => None,
                            },
                            _ => None,
                        }
                    };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let fields_blocked =
        submitting || held || receipt.is_some() || actions.is_empty() || pending_evidence;
    let show_evidence = actions
        .iter()
        .any(|action| transition_binds_evidence(action));
    let evidence_now = chosen_evidence.read().clone();
    let chosen_set = bindable_sets
        .iter()
        .find(|set| evidence_now.as_deref() == Some(set.id.as_str()))
        .cloned();
    let chosen_now = chosen.read().clone();
    let note_now = note.read().clone();
    let validation_now = validation.read().clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_detail = base.clone();
    let draft_actions = actions.clone();
    let draft_set = chosen_set.clone();
    let draft_sets = bindable_sets.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Task actions",
            h3 { class: "proj-h3", "Task actions" }
            p { class: "proj-muted", "The server decides which actions your role can take on this task. Choose an action and add a note when the action needs one." }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Task updated" }
                    p { class: "proj-muted", "Task {done.id} is now {done.state} (version {done.version}). Reload to review the task." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload project tasks"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload project tasks"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                span { class: "proj-label", "Action" }
                div { class: "proj-tabs", role: "group", aria_label: "Task actions",
                    for action in draft_actions.clone() {
                        button {
                            key: "{action}",
                            class: if chosen_now == action { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if chosen_now == action { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| chosen.set(action.to_owned()),
                            "{task_action_label(action)}"
                        }
                    }
                }
                if let Some(error) = &evidence_error {
                    {fail_block(error, on_retry_evidence)}
                }
                if show_evidence {
                    span { class: "proj-label", "Task evidence" }
                    div { class: "proj-tabs", role: "group", aria_label: "Task evidence",
                        button {
                            key: "evidence-none",
                            class: if evidence_now.is_none() { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if evidence_now.is_none() { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| chosen_evidence.set(None),
                            "No evidence"
                        }
                        for set in draft_sets.clone() {
                            button {
                                key: "evidence-{set.id}",
                                class: if evidence_now.as_deref() == Some(set.id.as_str()) { "proj-tab proj-tab-active" } else { "proj-tab" },
                                aria_pressed: if evidence_now.as_deref() == Some(set.id.as_str()) { "true" } else { "false" },
                                disabled: fields_blocked,
                                onclick: move |_| chosen_evidence.set(Some(set.id.clone())),
                                "{set.id} · {evidence_ready_count(&set)} ready"
                            }
                        }
                    }
                    p { class: "proj-muted", "Attach clean evidence files in Files first; clean evidence locks to the next submit, progress, or completion action." }
                    if pending_evidence {
                        p { class: "proj-muted", role: "status", "Wait for every selected file to pass security scanning before changing the task." }
                    }
                    if chosen_set.is_some() {
                        p { class: "proj-muted", role: "status", "Clean evidence will be locked to the next supported task action." }
                    }
                }
                label { class: "proj-label", r#for: "task-move-note-{detail.task.id}", "Note" }
                textarea {
                    id: "task-move-note-{detail.task.id}",
                    class: "proj-input",
                    value: "{note_now}",
                    disabled: fields_blocked,
                    oninput: move |event| note.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if submit_held(intent.read().is_some()) {
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = transition_task_key(&nonce, draft_detail.task.version);
                                match transition_task_draft_with_evidence(
                                    &draft_detail,
                                    &chosen.read().clone(),
                                    &note.read().clone(),
                                    draft_set.as_ref(),
                                    &key,
                                ) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => validation.set(Some(message)),
                                }
                            }
                            None => validation.set(Some("Refresh the page and try again.".to_owned())),
                        }
                    },
                    if submitting { "Saving…" } else { "Apply action" }
                }
            }
        }
    }
}

#[derive(Clone)]
enum TaskSave {
    Update(UpdateProjectTask),
    Revise(ReviseProjectTask),
}

#[component]
fn TaskEditPanel(
    port: EditorPort,
    detail: ProjectTaskDetail,
    on_saved: Callback<()>,
) -> Element {
    TaskEdit(port.0, detail, on_saved)
}

#[allow(non_snake_case)]
fn TaskEdit(
    port: Arc<dyn ProjectsPort>,
    detail: ProjectTaskDetail,
    on_saved: Callback<()>,
) -> Element {
    let options = assignee_options(&detail.options);
    let option_ids = assignee_ids(&options);
    let seed_assignee = edit_assignee_seed(&option_ids, &detail.task.assignee_user_id);
    let seed_due = detail
        .task
        .due_at
        .filter(|millis| *millis > 0)
        .map(day_text)
        .unwrap_or_default();
    let revise = task_can_revise(&detail);
    let heading = if revise { "Revise task" } else { "Edit task" };
    let saved_word = if revise { "revised" } else { "saved" };
    let seed_start = detail.start_approvers.join(", ");
    let seed_completion = detail.completion_approvers.join(", ");
    let mut title = use_signal(|| detail.task.title.clone());
    let mut description = use_signal(|| detail.task.description.clone());
    let mut due_date = use_signal(|| seed_due.clone());
    let mut start_approvers = use_signal(|| seed_start.clone());
    let mut completion_approvers = use_signal(|| seed_completion.clone());
    let mut reason = use_signal(String::new);
    let mut assignee = use_signal(|| seed_assignee.clone());
    let mut intent = use_signal(|| None::<TaskSave>);
    let mut validation = use_signal(|| None::<String>);
    let base = detail.clone();
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(ProjectTaskReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(TaskSave::Revise(draft)) => {
                    let receipt = p.revise_project_task(&draft).await?;
                    let readback = match p.get_project_task(&receipt.id).await {
                        Ok(Some(detail)) => assignee_readback_line(
                            &receipt.id,
                            receipt.version,
                            &receipt.state,
                            &draft.assignee_user_id,
                            &detail,
                        ),
                        _ => None,
                    };
                    Ok(Some((receipt, readback)))
                }
                Some(TaskSave::Update(draft)) => {
                    let receipt = p.update_project_task(&draft).await?;
                    let readback = match p.get_project_task(&receipt.id).await {
                        Ok(Some(detail)) => assignee_readback_line(
                            &receipt.id,
                            receipt.version,
                            &receipt.state,
                            &draft.assignee_user_id,
                            &detail,
                        ),
                        _ => None,
                    };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let due_now = due_date.read().clone();
    let start_now = start_approvers.read().clone();
    let completion_now = completion_approvers.read().clone();
    let reason_now = reason.read().clone();
    let assignee_now = assignee.read().clone();
    let validation_now = validation.read().clone();
    let fields_blocked = submitting || held || receipt.is_some() || options.is_empty();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_detail = base.clone();
    let draft_option_ids = option_ids.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "{heading}",
            h3 { class: "proj-h3", "{heading}" }
            p { class: "proj-muted", "Change the task title, details, assignee, due date or approvers. The server re-checks that you manage this task configuration." }
            if options.is_empty() {
                p { class: "proj-muted", role: "status", "No active staff member can own this task yet." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Task {saved_word}" }
                    p { class: "proj-muted", "Task {done.id} was {saved_word} ({done.state}, version {done.version}). Reload to review the task." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload project tasks"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload project tasks"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "task-revise-title-{detail.task.id}", "Title" }
                input {
                    id: "task-revise-title-{detail.task.id}",
                    class: "proj-input",
                    value: "{title_now}",
                    disabled: fields_blocked,
                    oninput: move |event| title.set(event.value()),
                }
                label { class: "proj-label", r#for: "task-revise-desc-{detail.task.id}", "Description" }
                textarea {
                    id: "task-revise-desc-{detail.task.id}",
                    class: "proj-input",
                    value: "{description_now}",
                    disabled: fields_blocked,
                    oninput: move |event| description.set(event.value()),
                }
                label { class: "proj-label", r#for: "task-revise-due-{detail.task.id}", "Due date (optional)" }
                input {
                    id: "task-revise-due-{detail.task.id}",
                    r#type: "date",
                    class: "proj-input",
                    value: "{due_now}",
                    disabled: fields_blocked,
                    oninput: move |event| due_date.set(event.value()),
                }
                label { class: "proj-label", r#for: "task-edit-start-{detail.task.id}", "Start approvers (optional)" }
                input {
                    id: "task-edit-start-{detail.task.id}",
                    class: "proj-input",
                    placeholder: "Member ids, comma-separated",
                    value: "{start_now}",
                    disabled: fields_blocked,
                    oninput: move |event| start_approvers.set(event.value()),
                }
                label { class: "proj-label", r#for: "task-edit-completion-{detail.task.id}", "Completion approvers (optional)" }
                input {
                    id: "task-edit-completion-{detail.task.id}",
                    class: "proj-input",
                    placeholder: "Member ids, comma-separated",
                    value: "{completion_now}",
                    disabled: fields_blocked,
                    oninput: move |event| completion_approvers.set(event.value()),
                }
                if revise {
                    label { class: "proj-label", r#for: "task-revise-reason-{detail.task.id}", "Revision reason" }
                    textarea {
                        id: "task-revise-reason-{detail.task.id}",
                        class: "proj-input",
                        value: "{reason_now}",
                        disabled: fields_blocked,
                        oninput: move |event| reason.set(event.value()),
                    }
                    p { class: "proj-muted", "A reviewed revision returns the task to draft. Submit it again to restart approvals." }
                }
                span { class: "proj-label", "Assignee" }
                if !options.is_empty() && !edit_assignee_chosen(&option_ids, &assignee_now) {
                    p { class: "proj-muted", role: "status", "{EDIT_ASSIGNEE_PLACEHOLDER}" }
                }
                div { class: "proj-tabs", role: "group", aria_label: "Task assignees",
                    for opt in options.clone() {
                        button {
                            key: "{opt.user_id}",
                            class: if assignee_now == opt.user_id { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if assignee_now == opt.user_id { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| assignee.set(opt.user_id.to_owned()),
                            "{opt.label}"
                        }
                    }
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if submit_held(intent.read().is_some()) {
                            return;
                        }
                        let picked = assignee.read().clone();
                        if !edit_assignee_chosen(&draft_option_ids, &picked) {
                            validation.set(Some(EDIT_ASSIGNEE_PLACEHOLDER.to_owned()));
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let built = if revise {
                                    let key = revise_task_key(&nonce, draft_detail.task.version);
                                    revise_task_draft(
                                        &draft_detail,
                                        &title.read().clone(),
                                        &description.read().clone(),
                                        &assignee.read().clone(),
                                        &due_date.read().clone(),
                                        &start_approvers.read().clone(),
                                        &completion_approvers.read().clone(),
                                        &reason.read().clone(),
                                        &key,
                                    )
                                    .map(TaskSave::Revise)
                                } else {
                                    let key = update_task_key(&nonce, draft_detail.task.version);
                                    update_task_draft(
                                        &draft_detail,
                                        &title.read().clone(),
                                        &description.read().clone(),
                                        &assignee.read().clone(),
                                        &due_date.read().clone(),
                                        &start_approvers.read().clone(),
                                        &completion_approvers.read().clone(),
                                        &key,
                                    )
                                    .map(TaskSave::Update)
                                };
                                match built {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => validation.set(Some(message)),
                                }
                            }
                            None => validation.set(Some("Refresh the page and try again.".to_owned())),
                        }
                    },
                    if submitting { "Saving…" } else if revise { "Save revision" } else { "Save task" }
                }
            }
        }
    }
}

#[component]
fn TaskDelegatePanel(
    port: EditorPort,
    detail: ProjectTaskDetail,
    members: Vec<String>,
    members_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    TaskDelegate(port.0, detail, members, members_ready, on_saved)
}

#[allow(non_snake_case)]
fn TaskDelegate(
    port: Arc<dyn ProjectsPort>,
    detail: ProjectTaskDetail,
    members: Vec<String>,
    members_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    let delegate_options: Vec<String> = members
        .iter()
        .filter(|seen| **seen != detail.task.assignee_user_id && !seen.is_empty())
        .cloned()
        .collect();
    let seed_delegate = delegate_options.first().cloned().unwrap_or_default();
    let mut delegate = use_signal(|| seed_delegate.clone());
    let mut expires_date = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<DelegateProjectTask>);
    let mut revoke_intent = use_signal(|| None::<RevokeProjectTaskDelegation>);
    let mut validation = use_signal(|| None::<String>);
    let base = detail.clone();
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            if let Some(draft) = revoke_intent.read().clone() {
                return p.revoke_project_task_delegation(&draft).await.map(Some);
            }
            match intent.read().clone() {
                Some(draft) => p.delegate_project_task(&draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let held_any = intent.read().is_some() || revoke_intent.read().is_some();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), held_any) {
        (Some(Ok(Some(done))), true) => (Some(done.clone()), None),
        (Some(Err(error)), true) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = held_any && (*got_submit).is_none();
    let delegate_now = delegate.read().clone();
    let expires_now = expires_date.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let active = detail.active_delegation.clone();
    let fields_blocked = submitting
        || held_any
        || receipt.is_some()
        || !members_ready
        || (active.is_none() && delegate_options.is_empty());
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        revoke_intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_detail = base.clone();
    let draft_options = delegate_options.clone();
    let submit_label = if submitting {
        "Saving…"
    } else if active.is_some() {
        "Revoke delegation"
    } else {
        "Delegate task"
    };
    rsx! {
        div { class: "proj-editor", aria_label: "Task delegation",
            h3 { class: "proj-h3", "Task delegation" }
            if let Some(delegation) = &active {
                p { class: "proj-muted", "Delegated to {delegation.delegate_user_id} until {day_text(delegation.expires_at)}. The server re-checks that you manage this task." }
            } else {
                p { class: "proj-muted", "Temporarily hand this task to another project member. The server re-checks sign-in, your manage permission, and active staff for the delegate." }
            }
            if !members_ready {
                p { class: "proj-muted", role: "status", "Delegation is available once the member list has loaded." }
            }
            if active.is_none() && members_ready && delegate_options.is_empty() {
                p { class: "proj-muted", role: "status", "No other project member can take this task yet." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Delegation updated" }
                    p { class: "proj-muted", "Task {done.id} delegation was saved ({done.state}, version {done.version}). Reload to review the task." }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload project tasks"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload project tasks"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                if active.is_none() {
                    span { class: "proj-label", "Delegate" }
                    div { class: "proj-tabs", role: "group", aria_label: "Task delegates",
                        for opt in delegate_options.clone() {
                            button {
                                key: "{opt}",
                                class: if delegate_now == opt { "proj-tab proj-tab-active" } else { "proj-tab" },
                                aria_pressed: if delegate_now == opt { "true" } else { "false" },
                                disabled: fields_blocked,
                                onclick: move |_| delegate.set(opt.to_owned()),
                                "{opt}"
                            }
                        }
                    }
                    label { class: "proj-label", r#for: "task-delegate-expires-{detail.task.id}", "Delegation expiry" }
                    input {
                        id: "task-delegate-expires-{detail.task.id}",
                        r#type: "date",
                        class: "proj-input",
                        value: "{expires_now}",
                        disabled: fields_blocked,
                        oninput: move |event| expires_date.set(event.value()),
                    }
                }
                label { class: "proj-label", r#for: "task-delegate-reason-{detail.task.id}", "Reason" }
                textarea {
                    id: "task-delegate-reason-{detail.task.id}",
                    class: "proj-input",
                    value: "{reason_now}",
                    disabled: fields_blocked,
                    oninput: move |event| reason.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() || revoke_intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                if draft_detail.active_delegation.is_some() {
                                    let key = revoke_task_key(&nonce, draft_detail.task.version);
                                    match revoke_task_draft(
                                        &draft_detail,
                                        &reason.read().clone(),
                                        &key,
                                    ) {
                                        Ok(draft) => {
                                            validation.set(None);
                                            revoke_intent.set(Some(draft));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        Err(message) => validation.set(Some(message)),
                                    }
                                } else {
                                    if !draft_options.iter().any(|seen| seen == &delegate.read().clone()) {
                                        validation.set(Some("Choose a delegate from the project members.".to_owned()));
                                        return;
                                    }
                                    let key = delegate_task_key(&nonce, draft_detail.task.version);
                                    match delegate_task_draft(
                                        &draft_detail,
                                        &delegate.read().clone(),
                                        &expires_date.read().clone(),
                                        &reason.read().clone(),
                                        &key,
                                    ) {
                                        Ok(draft) => {
                                            validation.set(None);
                                            intent.set(Some(draft));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        Err(message) => validation.set(Some(message)),
                                    }
                                }
                            }
                            None => validation.set(Some("Refresh the page and try again.".to_owned())),
                        }
                    },
                    "{submit_label}"
                }
            }
        }
    }
}

#[component]
fn TaskRecordPanel(
    port: EditorPort,
    project_id: String,
    task: ProjectTask,
    members: Vec<String>,
    members_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    TaskRecord(port.0, project_id, task, members, members_ready, on_saved)
}

#[allow(non_snake_case)]
fn TaskRecord(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    task: ProjectTask,
    members: Vec<String>,
    members_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want_id = task.id.clone();
    let want_project = project_id.clone();
    let detail = use_resource(move || {
        let p = bound.read().clone();
        let want_id = want_id.clone();
        async move {
            if want_id.is_empty() {
                Err(ProjectsError::Invalid("task id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project_task(&want_id).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let evidence_task = task.id.clone();
    let evidence_version = task.version;
    let evidence = use_resource(move || {
        let p = bound.read().clone();
        let wanted = evidence_task.clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.list_task_evidence_sets(&wanted, evidence_version).await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let got_evidence = evidence.read();
    let (evidence_sets, evidence_error) = match (*got_evidence).as_ref() {
        Some(Ok(page)) => (page.items.clone(), None),
        Some(Err(error)) => (Vec::new(), Some(error.clone())),
        _ => (Vec::new(), None),
    };
    let retry_evidence = Callback::new(move |_: ()| {
        let mut e = evidence;
        e.restart();
    });
    let got = detail.read();
    let retry_detail = Callback::new(move |_: ()| {
        let mut d = detail;
        d.restart();
    });
    let waiting = (*got).is_none();
    let detail_value = match (*got).as_ref() {
        Some(Ok(Some(found))) if found.task.project_id.as_deref() == Some(want_project.as_str()) => {
            Some(found.clone())
        }
        _ => None,
    };
    let missing = matches!((*got).as_ref(), Some(Ok(None)))
        || matches!((*got).as_ref(), Some(Ok(Some(found))) if found.task.project_id.as_deref() != Some(want_project.as_str()));
    let load_error = match (*got).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    rsx! {
        div {
            if waiting {
                p { class: "proj-muted", "Loading task…" }
            }
            if let Some(error) = &load_error {
                {fail_block(error, retry_detail)}
            }
            if missing {
                {not_found("Task not found")}
            }
            if let Some(found) = &detail_value {
                div { key: "task-detail-{found.task.id}-v{found.task.version}-{found.task.state}",
                    {project_task_detail(&found.task)}
                    if let Some(blocked) = &found.blocked_reason {
                        p { class: "proj-muted", role: "status", "Blocked: {blocked}" }
                    }
                    if task_approval_visible(found) {
                        div { class: "proj-editor", aria_label: "Approval",
                            h3 { class: "proj-h3", "Approval" }
                            if let Some(line) = approval_state_line(found) {
                                p { class: "proj-muted", "{line}" }
                            }
                            if let Some(line) = approval_current_line(found) {
                                p { key: "task-approval-current-{found.task.id}", class: "proj-muted", role: "status", "{line}" }
                            }
                            for step in &found.approval_steps {
                                p { key: "task-approval-step-{step.id}", class: "proj-muted", "{approval_step_line(step)}" }
                                if let Some(line) = approval_step_decision_line(step) {
                                    p { key: "task-approval-decision-{step.id}", class: "proj-muted", "{line}" }
                                }
                            }
                            if found.approval_steps.is_empty() {
                                p { class: "proj-muted", "The route is captured when submitted." }
                            }
                        }
                    }
                    if let Some(delegation) = &found.active_delegation {
                        p { class: "proj-muted", role: "status", "Delegated to {delegation.delegate_user_id} until {day_text(delegation.expires_at)}." }
                    }
                    if !task_transition_actions(found).is_empty() {
                        TaskTransitionPanel {
                            key: "task-move-{found.task.id}-v{found.task.version}",
                            port: EditorPort(port.clone()),
                            detail: found.clone(),
                            evidence_sets: evidence_sets.clone(),
                            evidence_error: evidence_error.clone(),
                            on_retry_evidence: retry_evidence,
                            on_saved,
                        }
                    }
                    if task_can_update(found) || task_can_revise(found) {
                        TaskEditPanel {
                            key: "task-edit-{found.task.id}-v{found.task.version}",
                            port: EditorPort(port.clone()),
                            detail: found.clone(),
                            on_saved,
                        }
                    }
                    if task_can_delegate(found)
                        || (found.active_delegation.is_some()
                            && found.permitted_actions.iter().any(|seen| seen == "delegate"))
                    {
                        TaskDelegatePanel {
                            key: "task-delegate-{found.task.id}-v{found.task.version}",
                            port: EditorPort(port.clone()),
                            detail: found.clone(),
                            members: members.clone(),
                            members_ready,
                            on_saved,
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn HandoffPreparePanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    owner_id: Option<String>,
    members: Vec<String>,
    members_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    HandoffPrepare(
        port.0,
        project_id,
        project_state,
        project_version,
        owner_id,
        members,
        members_ready,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn HandoffPrepare(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    owner_id: Option<String>,
    members: Vec<String>,
    members_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    let options = handoff_recipient_options(owner_id.as_deref(), &members);
    let seed_recipient = options.first().cloned().unwrap_or_default();
    let mut recipient = use_signal(|| seed_recipient.clone());
    let mut evidence = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PrepareHandoff>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let prior_owner = owner_id.clone();
    let submit: Resource<Result<Option<(crate::port::HandoffReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        let prior = prior_owner.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let done = p.prepare_handoff(&draft).await?;
                    let found = p
                        .list_handoffs(&draft.project_id)
                        .await
                        .ok()
                        .and_then(|page| {
                            page.items
                                .iter()
                                .find(|row| row.id == done.handoff_id)
                                .cloned()
                        });
                    let reread_project = p.get_project(&draft.project_id).await.ok().flatten();
                    let line = found.as_ref().and_then(|row| {
                        handoff_prepare_readback_line(
                            &draft.project_id,
                            prior.as_deref(),
                            &draft,
                            &done,
                            row,
                            reread_project.as_ref(),
                        )
                    });
                    Ok(Some((done, line)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, line)))), Some(_)) => (Some(done.clone()), line.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let recipient_now = recipient.read().clone();
    let evidence_now = evidence.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let fields_blocked =
        submitting || held || receipt.is_some() || !members_ready || options.is_empty() || frozen;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_project = project_id.clone();
    let draft_options = options.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Prepare handoff",
            h3 { class: "proj-h3", "Prepare handoff" }
            p { class: "proj-muted", "Only the project owner may prepare a handoff for an independent member. The server re-checks owner, membership, project state and snapshot readiness." }
            if !members_ready {
                p { class: "proj-muted", role: "status", "Preparing is available once the member list has loaded." }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. A handoff can only be prepared from an active project." }
            }
            if members_ready && options.is_empty() {
                p { class: "proj-muted", role: "status", "No member can receive this handoff yet. Add project members first." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Handoff prepared" }
                    p { class: "proj-muted", "Handoff {done.handoff_id} is {done.state} (project version {done.version}). Reload to review handoffs." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload handoffs"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload handoffs"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                span { class: "proj-label", "Recipient" }
                div { class: "proj-tabs", role: "group", aria_label: "Handoff recipients",
                    for opt in options.clone() {
                        button {
                            key: "{opt}",
                            class: if recipient_now == opt { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if recipient_now == opt { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| recipient.set(opt.to_owned()),
                            "{opt}"
                        }
                    }
                }
                label { class: "proj-label", r#for: "handoff-new-evidence-{project_id}", "Evidence" }
                textarea {
                    id: "handoff-new-evidence-{project_id}",
                    class: "proj-input",
                    value: "{evidence_now}",
                    disabled: fields_blocked,
                    oninput: move |event| evidence.set(event.value()),
                }
                label { class: "proj-label", r#for: "handoff-new-reason-{project_id}", "Reason" }
                textarea {
                    id: "handoff-new-reason-{project_id}",
                    class: "proj-input",
                    value: "{reason_now}",
                    disabled: fields_blocked,
                    oninput: move |event| reason.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        if !draft_options.iter().any(|seen| seen == &recipient.read().clone()) {
                            validation.set(Some("Choose a recipient from the project members.".to_owned()));
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = prepare_handoff_key(&nonce);
                                match prepare_handoff_draft(
                                    &draft_project,
                                    project_version,
                                    &recipient.read().clone(),
                                    &evidence.read().clone(),
                                    &reason.read().clone(),
                                    &key,
                                ) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Preparing…" } else { "Prepare handoff" }
                }
            }
        }
    }
}

#[component]
fn HandoffDecidePanel(
    port: EditorPort,
    project_id: String,
    project_version: i64,
    project_state: Option<String>,
    handoff: HandoffView,
    on_saved: Callback<()>,
) -> Element {
    HandoffDecide(
        port.0,
        project_id,
        project_version,
        project_state,
        handoff,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn HandoffDecide(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_version: i64,
    project_state: Option<String>,
    handoff: HandoffView,
    on_saved: Callback<()>,
) -> Element {
    let actions = handoff_actions(&handoff, project_state.as_deref());
    let seed_action = actions
        .first()
        .map(|seen| seen.to_string())
        .unwrap_or_default();
    let mut action = use_signal(|| seed_action.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<DecideHandoff>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let prior_handoff = handoff.clone();
    let submit: Resource<Result<Option<(crate::port::HandoffReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        let prior = prior_handoff.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let done = p.decide_handoff(&draft).await?;
                    let found = p
                        .list_handoffs(&draft.project_id)
                        .await
                        .ok()
                        .and_then(|page| {
                            page.items
                                .iter()
                                .find(|row| row.id == draft.handoff_id)
                                .cloned()
                        });
                    let reread_project = p.get_project(&draft.project_id).await.ok().flatten();
                    let line = found.as_ref().and_then(|row| {
                        handoff_decide_readback_line(
                            &draft.project_id,
                            &prior,
                            &draft,
                            &done,
                            row,
                            reread_project.as_ref(),
                        )
                    });
                    Ok(Some((done, line)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, line)))), Some(_)) => (Some(done.clone()), line.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let action_now = action.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let fields_blocked = submitting || held || receipt.is_some();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let handoff_id = handoff.id.clone();
    let handoff_version = handoff.version;
    let draft_project = project_id.clone();
    let draft_state = project_state.clone();
    let draft_handoff = handoff.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Decide handoff",
            h3 { class: "proj-h3", "Decide handoff" }
            p { class: "proj-muted", "Status {handoff.status} · Version {handoff_version} · Only the named recipient may accept or reject, only the preparer may cancel, and only the recipient may reopen an accepted handoff. The server re-checks the actor, project state and versions." }
            if actions.is_empty() {
                p { class: "proj-muted", role: "status", "This handoff cannot be decided from its current state." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Handoff updated" }
                    p { class: "proj-muted", "Handoff {done.handoff_id} moved the project to {done.state} (version {done.version}). Reload to review handoffs." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload handoffs"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload handoffs"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            if !actions.is_empty() {
                div { class: "proj-form",
                    span { class: "proj-label", "Decision" }
                    div { class: "proj-tabs", role: "group", aria_label: "Handoff decisions",
                        for act in actions.clone() {
                            button {
                                key: "{act}",
                                class: if action_now == act { "proj-tab proj-tab-active" } else { "proj-tab" },
                                aria_pressed: if action_now == act { "true" } else { "false" },
                                disabled: fields_blocked,
                                onclick: move |_| action.set(act.to_owned()),
                                "{handoff_label(act)}"
                            }
                        }
                    }
                    label { class: "proj-label", r#for: "handoff-decide-reason-{handoff_id}", "Reason" }
                    textarea {
                        id: "handoff-decide-reason-{handoff_id}",
                        class: "proj-input",
                        value: "{reason_now}",
                        disabled: fields_blocked,
                        oninput: move |event| reason.set(event.value()),
                    }
                    button {
                        class: "proj-btn",
                        type: "button",
                        disabled: fields_blocked,
                        onclick: move |_| {
                            if intent.read().is_some() {
                                let mut s = submit;
                                s.restart();
                                return;
                            }
                            match transition_nonce() {
                                Some(nonce) => {
                                    let key = decide_handoff_key(&nonce, handoff_version);
                                    match decide_handoff_draft(
                                        &draft_project,
                                        project_version,
                                        &draft_handoff,
                                        draft_state.as_deref(),
                                        &action.read().clone(),
                                        &reason.read().clone(),
                                        &key,
                                    ) {
                                        Ok(draft) => {
                                            validation.set(None);
                                            intent.set(Some(draft));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        Err(message) => {
                                            validation.set(Some(message));
                                        }
                                    }
                                }
                                None => {
                                    validation.set(Some("Refresh the page and try again.".to_owned()));
                                }
                            }
                        },
                        if submitting { "Deciding…" } else { "Decide handoff" }
                    }
                }
            }
        }
    }
}

#[component]
fn TaskCreateUnderPanel(
    port: EditorPort,
    allowed: bool,
    denied_reason: Option<String>,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    milestone: Milestone,
    assignees: Vec<AssigneeOption>,
    assignees_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    TaskCreateUnder(
        port.0,
        allowed,
        denied_reason,
        project_id,
        project_state,
        project_version,
        milestone,
        assignees,
        assignees_ready,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn TaskCreateUnder(
    port: Arc<dyn ProjectsPort>,
    allowed: bool,
    denied_reason: Option<String>,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    milestone: Milestone,
    assignees: Vec<AssigneeOption>,
    assignees_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    let seed_assignee = assignee_seed(&assignees, None);
    let mut title = use_signal(String::new);
    let mut description = use_signal(String::new);
    let mut due_date = use_signal(String::new);
    let mut start_approvers = use_signal(String::new);
    let mut completion_approvers = use_signal(String::new);
    let mut assignee = use_signal(|| seed_assignee.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<(CreateProjectTask, String, String, i64, Milestone)>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_allowed = allowed;
    let submit: Resource<
        Result<
            Option<((CreateProjectTaskReceipt, StructureReceipt), Option<String>)>,
            ProjectsError,
        >,
    > = use_resource(move || {
        let p = submit_port.clone();
        async move {
            if !submit_allowed {
                return Ok(None);
            }
            match intent.read().clone() {
                Some((create, reason, assign_key, expected_version, parent)) => {
                    let receipt = p.create_project_task(&create).await?;
                    let assign = child_task_assign_draft(
                        &create.project_id,
                        expected_version,
                        &parent,
                        &receipt.id,
                        receipt.version,
                        &reason,
                        &assign_key,
                    )
                    .map_err(ProjectsError::Invalid)?;
                    let placed = p.assign_task(&assign).await?;
                    let readback = match p.get_project_graph(&create.project_id).await {
                        Ok(Some(graph)) => {
                            let line = assigned_task_readback_line(
                                &placed,
                                &create.project_id,
                                &assign.milestone_id,
                                &graph,
                            );
                            match (line, p.get_wbs(&create.project_id).await) {
                                (Some(line), Ok(Some(wbs))) => {
                                    match assigned_task_wbs_reload_line(
                                        &placed,
                                        &create.project_id,
                                        &assign.milestone_id,
                                        &graph,
                                        &wbs,
                                    ) {
                                        Some(reload) => Some(format!("{line} {reload}")),
                                        None => Some(line),
                                    }
                                }
                                (line, _) => line,
                            }
                        }
                        _ => None,
                    };
                    Ok(Some(((receipt, placed), readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (placed, readback, submit_error) =
        match ((*got_submit).as_ref(), intent.read().clone()) {
            (Some(Ok(Some((done, latest)))), Some(_)) => {
                (Some(done.1.clone()), latest.clone(), None)
            }
            (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
            _ => (None, None, None),
        };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let due_now = due_date.read().clone();
    let start_now = start_approvers.read().clone();
    let completion_now = completion_approvers.read().clone();
    let assignee_now = assignee.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let assignable = assignable_package(&milestone.state);
    let milestone_state = milestone.state.clone();
    let milestone_title = milestone.title.clone();
    let fields_blocked = submitting
        || held
        || placed.is_some()
        || !allowed
        || !assignees_ready
        || assignees.is_empty()
        || frozen
        || !assignable;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_project = project_id.clone();
    let draft_milestone = milestone.clone();
    let draft_options = assignees.clone();
    let submit_reason = denied_reason.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Create task under this package",
            h3 { class: "proj-h3", "Create task under this package" }
            p { class: "proj-muted", "A new task is created in this project and assigned to {milestone_title}. Only the project owner may assign it, and the server re-checks sign-in, write permission, active staff for you and the assignee, the project, and the task, package and binding versions." }
            if let Some(reason) = &denied_reason {
                p { class: "proj-muted", role: "status", "{reason}" }
            }
            if !assignees_ready {
                p { class: "proj-muted", role: "status", "Creating is available once the project members have loaded." }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. New tasks are unavailable for this project." }
            }
            if !assignable {
                p { class: "proj-muted", role: "status", "This work package is {milestone_state}. Tasks can only be created under a planned or in-progress package." }
            }
            if assignees_ready && assignees.is_empty() {
                p { class: "proj-muted", role: "status", "No project member can own this task yet." }
            }
            if let Some(done) = &placed {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Task created under this package" }
                    p { class: "proj-muted", "Task {done.task_id.clone().unwrap_or_default()} is assigned to {milestone_title} (binding version {done.binding_version.unwrap_or_default()}, project version {done.version}). Reload to review the work breakdown." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload work breakdown"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload work breakdown"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "child-task-title-{project_id}-{milestone.id}", "Title" }
                input {
                    id: "child-task-title-{project_id}-{milestone.id}",
                    class: "proj-input",
                    value: "{title_now}",
                    disabled: fields_blocked,
                    oninput: move |event| title.set(event.value()),
                }
                label { class: "proj-label", r#for: "child-task-desc-{project_id}-{milestone.id}", "Description" }
                textarea {
                    id: "child-task-desc-{project_id}-{milestone.id}",
                    class: "proj-input",
                    value: "{description_now}",
                    disabled: fields_blocked,
                    oninput: move |event| description.set(event.value()),
                }
                label { class: "proj-label", r#for: "child-task-due-{project_id}-{milestone.id}", "Due date (optional)" }
                input {
                    id: "child-task-due-{project_id}-{milestone.id}",
                    r#type: "date",
                    class: "proj-input",
                    value: "{due_now}",
                    disabled: fields_blocked,
                    oninput: move |event| due_date.set(event.value()),
                }
                label { class: "proj-label", r#for: "child-task-start-{project_id}-{milestone.id}", "Start approvers (optional)" }
                input {
                    id: "child-task-start-{project_id}-{milestone.id}",
                    class: "proj-input",
                    placeholder: "Member ids, comma-separated",
                    value: "{start_now}",
                    disabled: fields_blocked,
                    oninput: move |event| start_approvers.set(event.value()),
                }
                label { class: "proj-label", r#for: "child-task-completion-{project_id}-{milestone.id}", "Completion approvers (optional)" }
                input {
                    id: "child-task-completion-{project_id}-{milestone.id}",
                    class: "proj-input",
                    placeholder: "Member ids, comma-separated",
                    value: "{completion_now}",
                    disabled: fields_blocked,
                    oninput: move |event| completion_approvers.set(event.value()),
                }
                p { class: "proj-muted", "A task with approvers needs a due date and starts as a draft for review." }
                span { class: "proj-label", "Assignee" }
                div { class: "proj-tabs", role: "group", aria_label: "Task assignees",
                    for opt in assignees.clone() {
                        button {
                            key: "{opt.user_id}",
                            class: if assignee_now == opt.user_id { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if assignee_now == opt.user_id { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| assignee.set(opt.user_id.clone()),
                            "{opt.label}"
                        }
                    }
                }
                label { class: "proj-label", r#for: "child-task-reason-{project_id}-{milestone.id}", "Reason" }
                textarea {
                    id: "child-task-reason-{project_id}-{milestone.id}",
                    class: "proj-input",
                    value: "{reason_now}",
                    disabled: fields_blocked,
                    oninput: move |event| reason.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        if !allowed {
                            validation.set(Some(
                                submit_reason
                                    .clone()
                                    .unwrap_or_else(|| TASK_LOCKED_TEXT.to_owned()),
                            ));
                            return;
                        }
                        if !assignee_allowed(&draft_options, &assignee.read().clone()) {
                            validation.set(Some("Choose an assignee from the project members.".to_owned()));
                            return;
                        }
                        if let Err(message) = structure_reason(&reason.read().clone()) {
                            validation.set(Some(message));
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = create_project_task_key(&nonce);
                                match create_project_task_draft(
                                    &draft_project,
                                    &title.read().clone(),
                                    &description.read().clone(),
                                    &assignee.read().clone(),
                                    &due_date.read().clone(),
                                    &start_approvers.read().clone(),
                                    &completion_approvers.read().clone(),
                                    &key,
                                ) {
                                    Ok(create) => {
                                        validation.set(None);
                                        intent.set(Some((
                                            create,
                                            reason.read().clone(),
                                            assign_task_key(&nonce),
                                            project_version,
                                            draft_milestone.clone(),
                                        )));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Creating…" } else { "Create task under this package" }
                }
            }
        }
    }
}

#[component]
fn TaskAssignPanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    milestone: Milestone,
    tasks: Vec<TaskOption>,
    tasks_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    TaskAssign(
        port.0,
        project_id,
        project_state,
        project_version,
        milestone,
        tasks,
        tasks_ready,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn TaskAssign(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    milestone: Milestone,
    tasks: Vec<TaskOption>,
    tasks_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    let seed_task = tasks
        .first()
        .map(|option| option.id.clone())
        .unwrap_or_default();
    let mut picked_task = use_signal(|| seed_task.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<AssignTask>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(StructureReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let receipt = p.assign_task(&draft).await?;
                    let readback = match p.get_project_graph(&draft.project_id).await {
                        Ok(Some(graph)) => {
                            let line = assigned_task_readback_line(
                                &receipt,
                                &draft.project_id,
                                &draft.milestone_id,
                                &graph,
                            );
                            match (line, p.get_wbs(&draft.project_id).await) {
                                (Some(line), Ok(Some(wbs))) => {
                                    match assigned_task_wbs_reload_line(
                                        &receipt,
                                        &draft.project_id,
                                        &draft.milestone_id,
                                        &graph,
                                        &wbs,
                                    ) {
                                        Some(reload) => Some(format!("{line} {reload}")),
                                        None => Some(line),
                                    }
                                }
                                (line, _) => line,
                            }
                        }
                        _ => None,
                    };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let picked_now = picked_task.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let assignable = assignable_package(&milestone.state);
    let milestone_state = milestone.state.clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let fields_blocked = submitting
        || held
        || receipt.is_some()
        || !tasks_ready
        || tasks.is_empty()
        || frozen
        || !assignable;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_project = project_id.clone();
    let draft_milestone = milestone.clone();
    let draft_tasks = tasks.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Assign task",
            h3 { class: "proj-h3", "Assign task" }
            p { class: "proj-muted", "Only the project owner may assign a task to this work package. The server re-checks owner, project state and task, package and binding versions." }
            if !tasks_ready {
                p { class: "proj-muted", role: "status", "Assigning is available once the project tasks have loaded." }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Tasks can only be assigned to an active project." }
            }
            if !assignable {
                p { class: "proj-muted", role: "status", "This work package is {milestone_state}. Tasks can only be assigned to a planned or in-progress package." }
            }
            if tasks_ready && tasks.is_empty() {
                p { class: "proj-muted", role: "status", "No project task can be assigned to this package yet." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Task assigned" }
                    p { class: "proj-muted", "Task {done.task_id.clone().unwrap_or_default()} is assigned to {milestone.title} (binding version {done.binding_version.unwrap_or_default()}, project version {done.version}). Reload to review the work breakdown." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload work breakdown"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload work breakdown"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                span { class: "proj-label", "Task" }
                div { class: "proj-tabs", role: "group", aria_label: "Project tasks to assign",
                    for option in tasks.clone() {
                        button {
                            key: "{option.id}",
                            class: if picked_now == option.id { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if picked_now == option.id { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| picked_task.set(option.id.clone()),
                            "{option.title} · {project_task_state_label(&option.state)}"
                        }
                    }
                }
                label { class: "proj-label", r#for: "structure-assign-reason-{milestone.id}", "Reason" }
                textarea {
                    id: "structure-assign-reason-{milestone.id}",
                    class: "proj-input",
                    value: "{reason_now}",
                    disabled: fields_blocked,
                    oninput: move |event| reason.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        let chosen = find_task_option(&draft_tasks, &picked_task.read().clone()).cloned();
                        let Some(option) = chosen else {
                            validation.set(Some("Choose a task to assign.".to_owned()));
                            return;
                        };
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = assign_task_key(&nonce);
                                match assign_task_option_draft(
                                    &draft_project,
                                    project_version,
                                    &draft_milestone,
                                    &option,
                                    &reason.read().clone(),
                                    &key,
                                ) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Assigning…" } else { "Assign task" }
                }
            }
        }
    }
}

#[component]
fn TaskUnassignPanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    milestone: Milestone,
    tasks: Vec<TaskOption>,
    tasks_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    TaskUnassign(
        port.0,
        project_id,
        project_state,
        project_version,
        milestone,
        tasks,
        tasks_ready,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn TaskUnassign(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    milestone: Milestone,
    tasks: Vec<TaskOption>,
    tasks_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    let seed_task = tasks
        .first()
        .map(|option| option.id.clone())
        .unwrap_or_default();
    let mut picked_task = use_signal(|| seed_task.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<UnassignTask>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let milestone_id = milestone.id.clone();
    let submit: Resource<Result<Option<(StructureReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        let milestone_id = milestone_id.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let receipt = p.unassign_task(&draft).await?;
                    let readback = match p.get_project_graph(&draft.project_id).await {
                        Ok(Some(graph)) => unassigned_task_readback_line(
                            &receipt,
                            &draft.project_id,
                            &milestone_id,
                            &graph,
                        ),
                        _ => None,
                    };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let picked_now = picked_task.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let assignable = assignable_package(&milestone.state);
    let milestone_state = milestone.state.clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let fields_blocked = submitting
        || held
        || receipt.is_some()
        || !tasks_ready
        || tasks.is_empty()
        || frozen
        || !assignable;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_project = project_id.clone();
    let draft_milestone = milestone.clone();
    let draft_tasks = tasks.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Unassign task",
            h3 { class: "proj-h3", "Unassign task" }
            p { class: "proj-muted", "Only the project owner may remove a task from its work package. The server re-checks owner, project state and task and binding versions." }
            if !tasks_ready {
                p { class: "proj-muted", role: "status", "Removing is available once the project tasks have loaded." }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Tasks can only be removed from an active project." }
            }
            if !assignable {
                p { class: "proj-muted", role: "status", "This work package is {milestone_state}. Tasks can only be removed from a planned or in-progress package." }
            }
            if tasks_ready && tasks.is_empty() {
                p { class: "proj-muted", role: "status", "No task in this package can be removed yet." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Task unassigned" }
                    p { class: "proj-muted", "Task {done.task_id.clone().unwrap_or_default()} was removed from its work package (project version {done.version}). Reload to review the work breakdown." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload work breakdown"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload work breakdown"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                span { class: "proj-label", "Task" }
                div { class: "proj-tabs", role: "group", aria_label: "Project tasks in this package",
                    for option in tasks.clone() {
                        button {
                            key: "{option.id}",
                            class: if picked_now == option.id { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if picked_now == option.id { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| picked_task.set(option.id.clone()),
                            "{option.title} · {project_task_state_label(&option.state)}"
                        }
                    }
                }
                label { class: "proj-label", r#for: "structure-unassign-reason-{milestone.id}", "Reason" }
                textarea {
                    id: "structure-unassign-reason-{milestone.id}",
                    class: "proj-input",
                    value: "{reason_now}",
                    disabled: fields_blocked,
                    oninput: move |event| reason.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        let chosen = find_task_option(&draft_tasks, &picked_task.read().clone()).cloned();
                        let Some(option) = chosen else {
                            validation.set(Some("Choose a task to remove.".to_owned()));
                            return;
                        };
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = unassign_task_key(&nonce);
                                match unassign_task_option_draft(
                                    &draft_project,
                                    project_version,
                                    &draft_milestone,
                                    &option,
                                    &reason.read().clone(),
                                    &key,
                                ) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Removing…" } else { "Unassign task" }
                }
            }
        }
    }
}

#[component]
fn LinkActualPanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    milestone: Milestone,
    sources: Vec<ActualOption>,
    sources_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    LinkActual(
        port.0,
        project_id,
        project_state,
        project_version,
        milestone,
        sources,
        sources_ready,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn LinkActual(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    project_version: i64,
    milestone: Milestone,
    sources: Vec<ActualOption>,
    sources_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    let seed_source = sources
        .first()
        .map(|option| format!("{}:{}", option.kind, option.id))
        .unwrap_or_default();
    let mut picked_source = use_signal(|| seed_source.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<LinkActual>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit: Resource<Result<Option<(StructureReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => {
                    let receipt = p.link_actual(&draft).await?;
                    let readback = match p.get_project_graph(&draft.project_id).await {
                        Ok(Some(graph)) => linked_actual_readback_line(
                            &receipt,
                            &draft.project_id,
                            &draft.milestone_id,
                            &draft.source_kind,
                            &draft.source_id,
                            draft.source_version,
                            &graph,
                        ),
                        _ => None,
                    };
                    Ok(Some((receipt, readback)))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let picked_now = picked_source.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let fields_blocked =
        submitting || held || receipt.is_some() || !sources_ready || sources.is_empty() || frozen;
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_project = project_id.clone();
    let draft_milestone = milestone.clone();
    let draft_sources = sources.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Link actual",
            h3 { class: "proj-h3", "Link approved actual" }
            p { class: "proj-muted", "Linking a work log requires the project owner; linking a cost allocation requires finance permission. The server re-checks approval, source and package versions and access." }
            if !sources_ready {
                p { class: "proj-muted", role: "status", "Linking is available once the approved sources have loaded." }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Actuals can only be linked to an active project." }
            }
            if sources_ready && sources.is_empty() {
                p { class: "proj-muted", role: "status", "No approved time or cost source can be linked yet." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Actual linked" }
                    p { class: "proj-muted", "Source {done.actual_id.clone().unwrap_or_default()} is linked to {milestone.title} (project version {done.version}). Reload to review the work breakdown." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload work breakdown"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload work breakdown"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                span { class: "proj-label", "Approved source" }
                div { class: "proj-tabs", role: "group", aria_label: "Approved actual sources",
                    for option in sources.clone() {
                        button {
                            key: "{option.kind}-{option.id}",
                            class: if picked_now == format!("{}:{}", option.kind, option.id) { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if picked_now == format!("{}:{}", option.kind, option.id) { "true" } else { "false" },
                            disabled: fields_blocked,
                            onclick: move |_| picked_source.set(format!("{}:{}", option.kind, option.id)),
                            "{actual_label(option.kind)} {option.id}"
                        }
                    }
                }
                label { class: "proj-label", r#for: "structure-link-reason-{milestone.id}", "Reason" }
                textarea {
                    id: "structure-link-reason-{milestone.id}",
                    class: "proj-input",
                    value: "{reason_now}",
                    disabled: fields_blocked,
                    oninput: move |event| reason.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        let picked_now = picked_source.read().clone();
                        let chosen = picked_now.split_once(':').and_then(|(kind, id)| {
                            find_actual(&draft_sources, kind, id).cloned()
                        });
                        let Some(source) = chosen else {
                            validation.set(Some("Choose an approved project time or cost source.".to_owned()));
                            return;
                        };
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = link_actual_key(&nonce);
                                match link_actual_draft(
                                    &draft_project,
                                    project_version,
                                    &draft_milestone,
                                    &source,
                                    &reason.read().clone(),
                                    &key,
                                ) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Linking…" } else { "Link actual" }
                }
            }
        }
    }
}

#[component]
fn AttachmentBindPanel(
    port: EditorPort,
    set: AttachmentSet,
    project: Option<Project>,
    on_saved: Callback<()>,
) -> Element {
    AttachmentBind(port.0, set, project, on_saved)
}

#[allow(non_snake_case)]
fn AttachmentBind(
    port: Arc<dyn ProjectsPort>,
    set: AttachmentSet,
    project: Option<Project>,
    on_saved: Callback<()>,
) -> Element {
    let bindable = project
        .as_ref()
        .is_some_and(|found| set_project_ready(&set, found));
    let mut intent = use_signal(|| None::<BindAttachment>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => p.bind_attachment(&draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let validation_now = validation.read().clone();
    let fields_blocked = submitting || held || receipt.is_some() || !bindable;
    let draft_set = set.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    rsx! {
        div { class: "proj-editor", aria_label: "Bind files",
            h3 { class: "proj-h3", "Bind files" }
            p { class: "proj-muted", "Binding attaches every scanned file in this set to the project and advances the project version. The server re-checks your access, the set state and the expected version." }
            if !bindable && !set_bindable(&set) {
                p { class: "proj-muted", role: "status", "This file set is already bound. Its files are attached to the project." }
            }
            if !bindable && set_bindable(&set) {
                p { class: "proj-muted", role: "status", "Binding is available once this set matches the active project at its current version. Reload the sets." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Files bound" }
                    p { class: "proj-muted", "Attachment {done.attachment_link_id} is {done.status} (project version {done.version}). Reload to review the sets." }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload sets"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload sets"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = bind_attachment_key(&nonce);
                                match bind_attachment_draft(&draft_set, &key) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Binding…" } else { "Bind files" }
                }
            }
        }
    }
}

fn link_status_detail(status: &AttachmentLinkStatus) -> Element {
    let source_state = status.source_state.as_deref().unwrap_or("none");
    let scan_result = status.scan_last_result.as_deref().unwrap_or("Not scanned");
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Link state" } dd { "{status.link_state}" } }
            div { class: "proj-field", dt { "Source state" } dd { "{source_state}" } }
            div { class: "proj-field", dt { "Scan" } dd { "{scan_result}" } }
            div { class: "proj-field", dt { "Scanned" } dd { "{day_text(status.scan_scanned_at.unwrap_or(0))}" } }
            div { class: "proj-field", dt { "Preview" } dd { if status.preview_available { "Ready" } else { "Not available" } } }
            div { class: "proj-field", dt { "Expires" } dd { "{day_text(status.expires_at)}" } }
        }
    }
}

#[component]
fn AttachmentOpenPanel(
    port: EditorPort,
    holding_slug: String,
    project_id: String,
    set_id: String,
    link: AttachmentLink,
) -> Element {
    AttachmentOpen(port.0, holding_slug, project_id, set_id, link)
}

#[allow(non_snake_case)]
fn AttachmentOpen(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
    set_id: String,
    link: AttachmentLink,
) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let mut want = use_signal(|| None::<String>);
    let check_project = project_id.clone();
    let check_set = set_id.clone();
    let status = use_resource(move || {
        let p = bound.read().clone();
        let pid = check_project.clone();
        let want_set = check_set.clone();
        async move {
            match want.read().clone() {
                Some(wanted) => {
                    let stamp = p.scope_stamp();
                    let outcome = p.get_attachment_link_status(&pid, &wanted).await;
                    let guarded = stamp_guard(&stamp, &bound.read().scope_stamp(), outcome);
                    guarded
                        .and_then(|done| {
                            if done.set_id == want_set {
                                Ok(done)
                            } else {
                                Err(ProjectsError::Unavailable(
                                    "malformed attachment link status row in projects response"
                                        .to_owned(),
                                ))
                            }
                        })
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got = status.read();
    let (checked, check_error) = match ((*got).as_ref(), want.read().clone()) {
        (Some(Ok(Some(done))), Some(wanted))
            if wanted == link.id && done.link_id == link.id && done.set_id == set_id =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(wanted)) if wanted == link.id => {
            (None, Some(error.clone()))
        }
        _ => (None, None),
    };
    let checking = matches!(want.read().clone(), Some(wanted) if wanted == link.id)
        && checked.is_none()
        && check_error.is_none();
    let check_link_id = link.id.clone();
    let retry_check = Callback::new(move |_: ()| {
        let mut r = status;
        r.restart();
    });
    let mut download_intent = use_signal(|| None::<&'static str>);
    let download_project = project_id.clone();
    let download_link = link.clone();
    let download = use_resource(move || {
        let p = bound.read().clone();
        let pid = download_project.clone();
        let lnk = download_link.clone();
        async move {
            match download_intent.read().clone() {
                Some(variant) => {
                    let stamp = p.scope_stamp();
                    let outcome = p
                        .download_attachment_content(&pid, &lnk, variant)
                        .await
                        .map(Some);
                    stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                }
                None => Ok(None),
            }
        }
    });
    let got_download = download.read();
    let (downloaded, download_error) = match (
        (*got_download).as_ref(),
        download_intent.read().clone(),
    ) {
        (Some(Ok(Some(()))), Some(variant)) => (Some(variant), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let downloading = download_intent.read().is_some()
        && downloaded.is_none()
        && download_error.is_none();
    let retry_download = Callback::new(move |_: ()| {
        download_intent.set(None);
        let mut r = download;
        r.restart();
    });
    let download_available = bound.read().attachment_download_available();
    let open_href = checked
        .as_ref()
        .filter(|seen| download_available && link_download_ready(&link, seen, &set_id))
        .and_then(|_| attachment_content_href(&holding_slug, &project_id, &link.id, "original"));
    let preview_href = checked
        .as_ref()
        .filter(|seen| {
            download_available
                && link_download_ready(&link, seen, &set_id)
                && seen.preview_available
                && link.preview_available
        })
        .and_then(|_| attachment_content_href(&holding_slug, &project_id, &link.id, "preview"));
    rsx! {
        div { class: "proj-row",
            span {
                span { class: "proj-row-title", "{link.filename}" }
                span { class: "proj-row-sub", "{link.media_type} · {link.link_state}" }
            }
            button {
                class: "proj-btn",
                disabled: checking,
                onclick: move |_| {
                    want.set(Some(check_link_id.clone()));
                    let mut r = status;
                    r.restart();
                },
                if checking { "Checking…" } else if checked.is_some() { "Check again" } else { "Check file" }
            }
            if let Some(error) = &check_error {
                {fail_block(error, retry_check)}
            }
            if let Some(seen) = &checked {
                {link_status_detail(seen)}
                if open_href.is_some() {
                    button {
                        class: "proj-btn",
                        disabled: downloading,
                        onclick: move |_| {
                            download_intent.set(Some("original"));
                            let mut r = download;
                            r.restart();
                        },
                        if downloading && download_intent.read().as_deref() == Some("original") { "Downloading…" } else { "Open original" }
                    }
                }
                if preview_href.is_some() {
                    button {
                        class: "proj-btn",
                        disabled: downloading,
                        onclick: move |_| {
                            download_intent.set(Some("preview"));
                            let mut r = download;
                            r.restart();
                        },
                        if downloading && download_intent.read().as_deref() == Some("preview") { "Opening…" } else { "Preview file" }
                    }
                }
                if let Some(error) = &download_error {
                    {fail_block(error, retry_download)}
                }
                if let Some(variant) = downloaded {
                    p { class: "proj-muted", role: "status", if variant == "preview" { "Preview opened." } else { "File downloaded." } }
                }
                p { class: "proj-muted", role: "status", "{link_open_hint(seen)}" }
            }
        }
    }
}

fn upload_status_detail(status: &UploadStatus) -> Element {
    let row = upload_status_row(status);
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Upload" } dd { "{row.id}" } }
            div { class: "proj-field", dt { "Scan status" } dd { "{status.status}" } }
            div { class: "proj-field", dt { "Link state" } dd { "{status.link_state}" } }
            div { class: "proj-field", dt { "Bindable" } dd { if status.bindable { "Ready to bind" } else { "Not ready to bind" } } }
            div { class: "proj-field", dt { "Scan attempts" } dd { "{status.scan_attempts}" } }
            div { class: "proj-field", dt { "Scanned" } dd { "{day_text(status.scanned_at.unwrap_or(0))}" } }
        }
    }
}

#[component]
fn AttachmentSetCreatePanel(port: EditorPort, project: Project, on_saved: Callback<()>) -> Element {
    AttachmentSetCreate(port.0, project, on_saved)
}

#[allow(non_snake_case)]
fn AttachmentSetCreate(
    port: Arc<dyn ProjectsPort>,
    project: Project,
    on_saved: Callback<()>,
) -> Element {
    let mut purpose = use_signal(|| "project_document".to_owned());
    let mut context_text = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreateAttachmentSet>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => p.create_attachment_set(&draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let validation_now = validation.read().clone();
    let purpose_now = purpose.read().clone();
    let context_now = context_text.read().clone();
    let frozen = project_frozen(&project.state);
    let fields_blocked = submitting || held || receipt.is_some() || frozen;
    let draft_project = project.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    rsx! {
        div { class: "proj-editor", aria_label: "Create file set",
            h3 { class: "proj-h3", "Create file set" }
            p { class: "proj-muted", "A file set stages uploads for this project at its current version. The server re-checks your access and the expected version before creating it." }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. File sets can only be created for an active project." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "File set created" }
                    p { class: "proj-muted", "Set {done.id} ({purpose_label(&done.purpose_key)}) is {done.state}. Reload to review the sets." }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload sets"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload sets"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                div { class: "proj-tabs", role: "group", aria_label: "File purpose",
                    for seen in attachment_purposes() {
                        button {
                            key: "{seen}",
                            class: if purpose_now == seen { "proj-tab proj-tab-active" } else { "proj-tab" },
                            type: "button",
                            disabled: fields_blocked,
                            aria_pressed: if purpose_now == seen { "true" } else { "false" },
                            onclick: move |_| purpose.set(seen.to_owned()),
                            "{purpose_label(seen)}"
                        }
                    }
                }
                label { class: "proj-label", r#for: "proj-attach-context", "File context (optional)" }
                input {
                    id: "proj-attach-context",
                    class: "proj-input",
                    maxlength: "180",
                    value: "{context_now}",
                    disabled: fields_blocked,
                    oninput: move |event| context_text.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = create_set_key(&nonce);
                                match create_set_draft(&draft_project, &purpose_now, &context_now, &key) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Creating…" } else if held { "Retry create" } else { "Create file set" }
                }
            }
        }
    }
}

#[component]
fn AttachmentStagePanel(
    port: EditorPort,
    set: AttachmentSet,
    project: Option<Project>,
    supersedes: Vec<SupersedeOption>,
    on_saved: Callback<()>,
) -> Element {
    AttachmentStage(port.0, set, project, supersedes, on_saved)
}

#[allow(non_snake_case)]
fn AttachmentStage(
    port: Arc<dyn ProjectsPort>,
    set: AttachmentSet,
    project: Option<Project>,
    supersedes: Vec<SupersedeOption>,
    on_saved: Callback<()>,
) -> Element {
    let stageable = project
        .as_ref()
        .is_some_and(|found| set_project_ready(&set, found));
    let mut picked_file = use_signal(|| None::<dioxus::html::FileData>);
    let upload_file = use_signal(|| None::<UploadFile>);
    let pick_failed = use_signal(|| None::<String>);
    let mut caption = use_signal(String::new);
    let mut supersede_pick = use_signal(|| None::<String>);
    let mut reserve_intent = use_signal(|| None::<ReserveAttachmentFile>);
    let mut complete_intent = use_signal(|| None::<CompleteAttachmentUpload>);
    let mut status_want = use_signal(|| None::<String>);
    let mut validation = use_signal(|| None::<String>);
    let picked_read = use_resource(move || {
        let picked = picked_file;
        async move {
            match picked.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    match upload_media_type(&name, data.content_type().as_deref()) {
                        Some(media_type) if (1..=(10 * 1024 * 1024u64)).contains(&size) => {
                            match data.read_bytes().await {
                                Ok(bytes) => Ok(Some(UploadFile {
                                    name,
                                    media_type,
                                    bytes: Arc::new(bytes.to_vec()),
                                })),
                                Err(_) => Err("The selected file could not be read.".to_owned()),
                            }
                        }
                        _ => {
                            Err("Select a PDF, image, or document between 1 byte and 10 MB."
                                .to_owned())
                        }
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
            if pick_failed.read().is_some() {
                let mut failed = pick_failed;
                failed.set(None);
            }
        }
        Some(Err(message)) => {
            if pick_failed.read().as_deref() != Some(message.as_str()) {
                let mut failed = pick_failed;
                failed.set(Some(message.clone()));
            }
        }
        _ => {}
    });
    let reserve_port = port.clone();
    let reserve = use_resource(move || {
        let p = reserve_port.clone();
        async move {
            match reserve_intent.read().clone() {
                Some(draft) => p.reserve_attachment_file(&draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let complete_port = port.clone();
    let complete = use_resource(move || {
        let p = complete_port.clone();
        async move {
            match complete_intent.read().clone() {
                Some(draft) => p.complete_attachment_upload(&draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let status_port = port.clone();
    let status = use_resource(move || {
        let p = status_port.clone();
        async move {
            match status_want.read().clone() {
                Some(upload_id) => p.get_attachment_upload_status(&upload_id).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_reserve = reserve.read();
    let (reservation, reserve_error) =
        match ((*got_reserve).as_ref(), reserve_intent.read().clone()) {
            (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
            (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        };
    let got_complete = complete.read();
    let (completed, complete_error) =
        match ((*got_complete).as_ref(), complete_intent.read().clone()) {
            (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
            (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        };
    let got_status = status.read();
    let (status_now, status_error) = match ((*got_status).as_ref(), status_want.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let reserve_submitting = reserve_intent.read().is_some() && (*got_reserve).is_none();
    let reserve_held = reserve_intent.read().is_some();
    let complete_submitting = complete_intent.read().is_some() && (*got_complete).is_none();
    let complete_held = complete_intent.read().is_some();
    let status_submitting = status_want.read().is_some() && (*got_status).is_none();
    let validation_now = validation.read().clone();
    let pick_now = pick_failed.read().clone();
    let file_now = upload_file.read().clone();
    let caption_now = caption.read().clone();
    let busy = reserve_submitting || complete_submitting || status_submitting;
    let fields_blocked = busy || reserve_held || completed.is_some() || !stageable;
    let draft_set = set.clone();
    let reservation_now = reservation.clone();
    let completed_id = completed.as_ref().map(|done| done.upload_id.clone());
    let retry_reserve = Callback::new(move |_: ()| {
        let mut s = reserve;
        s.restart();
    });
    let retry_complete = Callback::new(move |_: ()| {
        let mut s = complete;
        s.restart();
    });
    let retry_status = Callback::new(move |_: ()| {
        let mut s = status;
        s.restart();
    });
    let supersede_now = supersede_pick.read().clone();
    let replaced = supersede_now
        .as_ref()
        .and_then(|id| find_supersede_option(&supersedes, id))
        .cloned();
    let draft_supersedes = supersedes.clone();
    let reload = Callback::new(move |_: ()| {
        reserve_intent.set(None);
        complete_intent.set(None);
        status_want.set(None);
        supersede_pick.set(None);
        validation.set(None);
        let mut r = reserve;
        r.restart();
        let mut c = complete;
        c.restart();
        let mut s = status;
        s.restart();
        on_saved.call(());
    });
    rsx! {
        div { class: "proj-editor", aria_label: "Stage file",
            h3 { class: "proj-h3", "Stage file" }
            p { class: "proj-muted", "Reserve an upload slot, send the file bytes, then check its security scan. Only scanned files can be bound." }
            if !stageable && !set_bindable(&set) {
                p { class: "proj-muted", role: "status", "This file set is already bound. Its files are attached to the project." }
            }
            if !stageable && set_bindable(&set) {
                p { class: "proj-muted", role: "status", "Staging is available once this set matches the active project at its current version. Reload the sets." }
            }
            if let Some(done) = &completed {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", if done.replay { "File already uploaded" } else { "File uploaded" } }
                    p { class: "proj-muted", "Upload {done.upload_id} is {done.status}. Check the scan status below, then reload the sets." }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            status_want.set(completed_id.clone());
                            let mut s = status;
                            s.restart();
                        },
                        if status_submitting { "Checking…" } else { "Check scan status" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload sets"
                    }
                }
            }
            if let Some(error) = &status_error {
                {fail_block(error, retry_status)}
            }
            if let Some(done) = &status_now {
                {upload_status_detail(done)}
            }
            if let Some(error) = &complete_error {
                {write_fail_block(error, retry_complete, reload)}
            }
            if let Some(error) = &reserve_error {
                {write_fail_block(error, retry_reserve, reload)}
            }
            if let Some(message) = &pick_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            if let Some(done) = &reservation {
                p { class: "proj-muted", role: "status", "Reserved upload {done.upload_id} for link {done.link_id}." }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "proj-attach-file", "Photo or document (up to 10 MB)" }
                input {
                    id: "proj-attach-file",
                    class: "proj-input",
                    r#type: "file",
                    accept: ".pdf,.jpg,.jpeg,.png,.gif,.webp,.txt,.doc,.docx,.xlsx,.pptx,.zip",
                    disabled: fields_blocked,
                    onchange: move |event| {
                        if let Some(data) = event.files().into_iter().next() {
                            picked_file.set(Some(data));
                        }
                    },
                }
                if let Some(file) = &file_now {
                    p { class: "proj-muted", "{file.name} · {file.bytes.len()} bytes" }
                }
                label { class: "proj-label", r#for: "proj-attach-caption", "Caption (optional)" }
                input {
                    id: "proj-attach-caption",
                    class: "proj-input",
                    maxlength: "1000",
                    value: "{caption_now}",
                    disabled: fields_blocked,
                    oninput: move |event| caption.set(event.value()),
                }
                if stageable && !supersedes.is_empty() {
                    span { class: "proj-label", "Replace a bound file (optional)" }
                    p { class: "proj-muted", "A replacement corrects bound evidence with a new file in this set. The bound file stays in its set history; only the new file is staged here." }
                    div { class: "proj-tabs", role: "group", aria_label: "Bound file to replace",
                        button {
                            key: "supersede-none",
                            class: if supersede_now.is_none() { "proj-tab proj-tab-active" } else { "proj-tab" },
                            aria_pressed: if supersede_now.is_none() { "true" } else { "false" },
                            type: "button",
                            disabled: fields_blocked,
                            onclick: move |_| supersede_pick.set(None),
                            "New file only"
                        }
                        for option in supersedes.clone() {
                            button {
                                key: "supersede-{option.link.id}",
                                class: if supersede_now.as_ref() == Some(&option.link.id) { "proj-tab proj-tab-active" } else { "proj-tab" },
                                aria_pressed: if supersede_now.as_ref() == Some(&option.link.id) { "true" } else { "false" },
                                type: "button",
                                disabled: fields_blocked,
                                onclick: move |_| supersede_pick.set(Some(option.link.id.clone())),
                                "{option.link.filename}"
                            }
                        }
                    }
                    if let Some(option) = &replaced {
                        p { class: "proj-muted", role: "status", "This upload replaces bound file {option.link.filename}." }
                    }
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if reserve_intent.read().is_some() {
                            let mut s = reserve;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = reserve_file_key(&nonce);
                                let picked = upload_file.read().clone();
                                let replace = supersede_pick
                                    .read()
                                    .clone()
                                    .and_then(|id| find_supersede_option(&draft_supersedes, &id).cloned());
                                match picked {
                                    Some(file) => {
                                        let drafted = match &replace {
                                            Some(option) => reserve_supersede_draft(
                                                &draft_set,
                                                &file,
                                                &caption_now,
                                                &option.set,
                                                &option.link,
                                                &key,
                                            ),
                                            None => {
                                                if supersede_pick.read().is_some() {
                                                    Err("Reload the bound files and try again.".to_owned())
                                                } else {
                                                    reserve_file_draft(&draft_set, &file, &caption_now, &key)
                                                }
                                            }
                                        };
                                        match drafted {
                                            Ok(draft) => {
                                                validation.set(None);
                                                reserve_intent.set(Some(draft));
                                                let mut s = reserve;
                                                s.restart();
                                            }
                                            Err(message) => {
                                                validation.set(Some(message));
                                            }
                                        }
                                    }
                                    None => {
                                        validation.set(Some("Select a file first.".to_owned()));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if reserve_submitting { "Reserving…" } else if reserve_held && reservation.is_none() { "Retry reservation" } else { "Reserve upload" }
                }
                if let Some(done) = reservation_now.clone() {
                    button {
                        class: "proj-btn",
                        type: "button",
                        disabled: complete_submitting || complete_held || completed.is_some(),
                        onclick: move |_| {
                            if complete_intent.read().is_some() {
                                let mut s = complete;
                                s.restart();
                                return;
                            }
                            let picked = upload_file.read().clone();
                            match picked {
                                Some(file) => {
                                    match complete_upload_draft(&done, &file) {
                                        Ok(draft) => {
                                            validation.set(None);
                                            complete_intent.set(Some(draft));
                                            let mut s = complete;
                                            s.restart();
                                        }
                                        Err(message) => {
                                            validation.set(Some(message));
                                        }
                                    }
                                }
                                None => {
                                    validation.set(Some("Reload the file set and try again.".to_owned()));
                                }
                            }
                        },
                        if complete_submitting { "Uploading…" } else if complete_held && completed.is_none() { "Retry upload" } else { "Upload file" }
                    }
                }
            }
        }
    }
}

#[component]
fn WorkerOptionTabs(
    options: Vec<(String, String)>,
    selected: String,
    label: String,
    disabled: bool,
    on_pick: Callback<String>,
) -> Element {
    WorkerOptions(options, selected, label, disabled, on_pick)
}

#[allow(non_snake_case)]
fn WorkerOptions(
    options: Vec<(String, String)>,
    selected: String,
    label: String,
    disabled: bool,
    on_pick: Callback<String>,
) -> Element {
    rsx! {
        div { class: "proj-tabs", role: "group", aria_label: "{label}",
            for (value, text) in options {
                button {
                    key: "{value}",
                    class: if selected == value { "proj-tab proj-tab-active" } else { "proj-tab" },
                    aria_pressed: if selected == value { "true" } else { "false" },
                    disabled: disabled,
                    onclick: move |_| on_pick.call(value.clone()),
                    "{text}"
                }
            }
        }
    }
}

#[component]
fn WorkerCreatePanel(port: EditorPort, view: WorkerStartupView, on_saved: Callback<()>) -> Element {
    WorkerCreate(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn WorkerCreate(
    port: Arc<dyn ProjectsPort>,
    view: WorkerStartupView,
    on_saved: Callback<()>,
) -> Element {
    let mut fields = use_signal(WorkerFields::default);
    let mut intent = use_signal(|| None::<PrepareWorker>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => p.prepare_worker(&draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let now = fields.read().clone();
    let validation_now = validation.read().clone();
    let fields_blocked = submitting || held || receipt.is_some();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_view = Arc::new(view.clone());
    let branch_options: Vec<(String, String)> = view
        .branches
        .iter()
        .map(|seen| (seen.id.clone(), seen.name.clone()))
        .collect();
    let mut department_options = vec![(String::new(), "None".to_owned())];
    department_options.extend(
        view.departments
            .iter()
            .map(|seen| (seen.id.clone(), seen.name.clone())),
    );
    let mut manager_options = vec![(String::new(), "None".to_owned())];
    manager_options.extend(
        view.managers
            .iter()
            .map(|seen| (seen.id.clone(), seen.name.clone())),
    );
    let mut level_options = vec![(String::new(), "None".to_owned())];
    level_options.extend(
        view.levels
            .iter()
            .map(|seen| (seen.id.clone(), seen.name.clone())),
    );
    let mut position_options = vec![(String::new(), "None".to_owned())];
    position_options.extend(
        view.positions
            .iter()
            .map(|seen| (seen.id.clone(), seen.title.clone())),
    );
    let employment_options: Vec<(String, String)> =
        ["salaried", "daily", "hourly", "shift", "contractor"]
            .iter()
            .map(|seen| (seen.to_string(), seen.to_string()))
            .collect();
    let currency_options: Vec<(String, String)> = ["USD", "EUR", "GBP", "THB", "SGD", "CAD"]
        .iter()
        .map(|seen| (seen.to_string(), seen.to_string()))
        .collect();
    rsx! {
        div { class: "proj-editor", aria_label: "Prepare employee profile",
            h3 { class: "proj-h3", "Prepare employee profile" }
            p { class: "proj-muted", "Creates a new employee profile for the reviewed Company account. Placement is HR-only; it grants no system access, compensation, pay group or leave entitlement. The server re-checks HR authority and purchase." }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Worker profile prepared" }
                    p { class: "proj-muted", "Profile {done.id} is version {done.version}. Reload the worker status to review it." }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload worker status"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload worker status"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "worker-create-legal", "Legal name" }
                input {
                    id: "worker-create-legal",
                    class: "proj-input",
                    value: "{now.legal_name}",
                    disabled: fields_blocked,
                    oninput: move |event| { let mut next = fields.read().clone(); next.legal_name = event.value(); fields.set(next); },
                }
                label { class: "proj-label", r#for: "worker-create-preferred", "Preferred name" }
                input {
                    id: "worker-create-preferred",
                    class: "proj-input",
                    value: "{now.preferred_name}",
                    disabled: fields_blocked,
                    oninput: move |event| { let mut next = fields.read().clone(); next.preferred_name = event.value(); fields.set(next); },
                }
                label { class: "proj-label", r#for: "worker-create-phone", "Phone" }
                input {
                    id: "worker-create-phone",
                    class: "proj-input",
                    value: "{now.phone}",
                    disabled: fields_blocked,
                    oninput: move |event| { let mut next = fields.read().clone(); next.phone = event.value(); fields.set(next); },
                }
                label { class: "proj-label", r#for: "worker-create-work-email", "Work email" }
                input {
                    id: "worker-create-work-email",
                    class: "proj-input",
                    value: "{now.work_email}",
                    disabled: fields_blocked,
                    oninput: move |event| { let mut next = fields.read().clone(); next.work_email = event.value(); fields.set(next); },
                }
                label { class: "proj-label", r#for: "worker-create-work-phone", "Work phone" }
                input {
                    id: "worker-create-work-phone",
                    class: "proj-input",
                    value: "{now.work_phone}",
                    disabled: fields_blocked,
                    oninput: move |event| { let mut next = fields.read().clone(); next.work_phone = event.value(); fields.set(next); },
                }
                label { class: "proj-label", r#for: "worker-create-country", "Country code" }
                input {
                    id: "worker-create-country",
                    class: "proj-input",
                    value: "{now.country_code}",
                    disabled: fields_blocked,
                    oninput: move |event| { let mut next = fields.read().clone(); next.country_code = event.value(); fields.set(next); },
                }
                span { class: "proj-label", "Branch" }
                WorkerOptionTabs {
                    options: branch_options,
                    selected: now.branch_id.clone(),
                    label: "Worker branches".to_owned(),
                    disabled: fields_blocked,
                    on_pick: Callback::new(move |value: String| { let mut next = fields.read().clone(); next.branch_id = value; next.department_id = String::new(); fields.set(next); }),
                }
                span { class: "proj-label", "Department" }
                WorkerOptionTabs {
                    options: department_options,
                    selected: now.department_id.clone(),
                    label: "Worker departments".to_owned(),
                    disabled: fields_blocked,
                    on_pick: Callback::new(move |value: String| { let mut next = fields.read().clone(); next.department_id = value; fields.set(next); }),
                }
                label { class: "proj-label", r#for: "worker-create-title", "Job title" }
                input {
                    id: "worker-create-title",
                    class: "proj-input",
                    value: "{now.job_title}",
                    disabled: fields_blocked,
                    oninput: move |event| { let mut next = fields.read().clone(); next.job_title = event.value(); fields.set(next); },
                }
                span { class: "proj-label", "Employment type" }
                WorkerOptionTabs {
                    options: employment_options,
                    selected: now.employment_type.clone(),
                    label: "Employment types".to_owned(),
                    disabled: fields_blocked,
                    on_pick: Callback::new(move |value: String| { let mut next = fields.read().clone(); next.employment_type = value; fields.set(next); }),
                }
                label { class: "proj-label", r#for: "worker-create-start", "Start date" }
                input {
                    id: "worker-create-start",
                    class: "proj-input",
                    r#type: "date",
                    value: "{now.start_date}",
                    disabled: fields_blocked,
                    oninput: move |event| { let mut next = fields.read().clone(); next.start_date = event.value(); fields.set(next); },
                }
                span { class: "proj-label", "Currency" }
                WorkerOptionTabs {
                    options: currency_options,
                    selected: now.currency.clone(),
                    label: "Currencies".to_owned(),
                    disabled: fields_blocked,
                    on_pick: Callback::new(move |value: String| { let mut next = fields.read().clone(); next.currency = value; fields.set(next); }),
                }
                span { class: "proj-label", "Manager" }
                WorkerOptionTabs {
                    options: manager_options,
                    selected: now.manager_person_id.clone(),
                    label: "Managers".to_owned(),
                    disabled: fields_blocked,
                    on_pick: Callback::new(move |value: String| { let mut next = fields.read().clone(); next.manager_person_id = value; fields.set(next); }),
                }
                span { class: "proj-label", "Level" }
                WorkerOptionTabs {
                    options: level_options,
                    selected: now.level_id.clone(),
                    label: "Levels".to_owned(),
                    disabled: fields_blocked,
                    on_pick: Callback::new(move |value: String| { let mut next = fields.read().clone(); next.level_id = value; fields.set(next); }),
                }
                span { class: "proj-label", "Position" }
                WorkerOptionTabs {
                    options: position_options,
                    selected: now.position_id.clone(),
                    label: "Positions".to_owned(),
                    disabled: fields_blocked,
                    on_pick: Callback::new(move |value: String| { let mut next = fields.read().clone(); next.position_id = value; fields.set(next); }),
                }
                label { class: "proj-label", r#for: "worker-create-reason", "Reason" }
                textarea {
                    id: "worker-create-reason",
                    class: "proj-input",
                    value: "{now.reason}",
                    disabled: fields_blocked,
                    oninput: move |event| { let mut next = fields.read().clone(); next.reason = event.value(); fields.set(next); },
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = prepare_worker_key(&nonce);
                                match create_worker_draft(&draft_view, &fields.read().clone(), &key) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => validation.set(Some(message)),
                                }
                            }
                            None => validation.set(Some("Refresh the page and try again.".to_owned())),
                        }
                    },
                    if submitting { "Preparing…" } else { "Prepare employee profile" }
                }
            }
        }
    }
}

#[component]
fn WorkerLinkPanel(port: EditorPort, view: WorkerStartupView, on_saved: Callback<()>) -> Element {
    WorkerLink(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn WorkerLink(
    port: Arc<dyn ProjectsPort>,
    view: WorkerStartupView,
    on_saved: Callback<()>,
) -> Element {
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PrepareWorker>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => p.prepare_worker(&draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let fields_blocked = submitting || held || receipt.is_some();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_view = Arc::new(view.clone());
    let person_text = view
        .person
        .as_ref()
        .map(|seen| format!("{} (version {})", seen.legal_name, seen.version))
        .unwrap_or_default();
    let engagement_text = view
        .engagement
        .as_ref()
        .map(|seen| format!("{} version {}", seen.id, seen.version))
        .unwrap_or_default();
    rsx! {
        div { class: "proj-editor", aria_label: "Link original employee profile",
            h3 { class: "proj-h3", "Link original employee profile" }
            p { class: "proj-muted", "Links the reviewed employee profile {person_text} and engagement {engagement_text} to the selected Company account. The server re-checks HR authority, versions and purchase." }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Worker profile linked" }
                    p { class: "proj-muted", "Profile {done.id} is now version {done.version}. Reload the worker status to review it." }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload worker status"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload worker status"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "worker-link-reason", "Reason" }
                textarea {
                    id: "worker-link-reason",
                    class: "proj-input",
                    value: "{reason_now}",
                    disabled: fields_blocked,
                    oninput: move |event| reason.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = link_worker_key(&nonce);
                                match link_worker_draft(&draft_view, &reason.read().clone(), &key) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => validation.set(Some(message)),
                                }
                            }
                            None => validation.set(Some("Refresh the page and try again.".to_owned())),
                        }
                    },
                    if submitting { "Linking…" } else { "Link employee profile" }
                }
            }
        }
    }
}

#[component]
fn WorkerCancelPanel(port: EditorPort, view: WorkerStartupView, on_saved: Callback<()>) -> Element {
    WorkerCancel(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn WorkerCancel(
    port: Arc<dyn ProjectsPort>,
    view: WorkerStartupView,
    on_saved: Callback<()>,
) -> Element {
    let mut intent = use_signal(|| None::<WorkerCancelDraft>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => p
                    .cancel_worker_placement(
                        &draft.person_id,
                        &draft.case_id,
                        draft.expected_version,
                        &draft.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let validation_now = validation.read().clone();
    let fields_blocked = submitting || held || receipt.is_some();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_view = Arc::new(view.clone());
    let placement_text = view
        .placement
        .as_ref()
        .map(|seen| format!("{} · {} · version {}", seen.id, seen.status, seen.version))
        .unwrap_or_default();
    rsx! {
        div { class: "proj-editor", aria_label: "Cancel future placement",
            h3 { class: "proj-h3", "Cancel future placement" }
            p { class: "proj-muted", "Cancels the scheduled placement {placement_text} before it takes effect. The server re-checks HR authority and the expected version." }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Placement cancelled" }
                    p { class: "proj-muted", "Placement {done.id} is {done.status}. Reload the worker status to review it." }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload worker status"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload worker status"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let version = draft_view.placement.as_ref().map(|seen| seen.version).unwrap_or(0);
                                let key = cancel_worker_key(&nonce, version);
                                match cancel_worker_draft(&draft_view, &key) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => validation.set(Some(message)),
                                }
                            }
                            None => validation.set(Some("Refresh the page and try again.".to_owned())),
                        }
                    },
                    if submitting { "Cancelling…" } else { "Cancel future placement" }
                }
            }
        }
    }
}

#[component]
fn WorkerPlacementPanel(
    port: EditorPort,
    view: WorkerStartupView,
    on_saved: Callback<()>,
) -> Element {
    WorkerPlacementStep(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn WorkerPlacementStep(
    port: Arc<dyn ProjectsPort>,
    view: WorkerStartupView,
    on_saved: Callback<()>,
) -> Element {
    let person_id = view
        .person
        .as_ref()
        .map(|seen| seen.id.clone())
        .unwrap_or_default();
    let mut position_id = use_signal(String::new);
    let mut manager_person_id = use_signal(String::new);
    let mut effective_text = use_signal(String::new);
    let mut timezone = use_signal(|| "Asia/Bangkok".to_owned());
    let mut reason = use_signal(String::new);
    let mut preview_intent = use_signal(|| None::<WorkerPlacement>);
    let mut submit_intent = use_signal(|| None::<WorkerPlacement>);
    let mut validation = use_signal(|| None::<String>);
    let preview_port = port.clone();
    let preview_person = person_id.clone();
    let preview = use_resource(move || {
        let p = preview_port.clone();
        let person = preview_person.clone();
        async move {
            match preview_intent.read().clone() {
                Some(draft) => p.preview_worker_placement(&person, &draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let submit_port = port.clone();
    let submit_person = person_id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let person = submit_person.clone();
        async move {
            match submit_intent.read().clone() {
                Some(draft) => p.submit_worker_placement(&person, &draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_preview = preview.read();
    let (preview_done, preview_error) =
        match ((*got_preview).as_ref(), preview_intent.read().clone()) {
            (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
            (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        };
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), submit_intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let previewing = preview_intent.read().is_some() && (*got_preview).is_none();
    let submitting = submit_intent.read().is_some() && (*got_submit).is_none();
    let held = preview_intent.read().is_some() || submit_intent.read().is_some();
    let validation_now = validation.read().clone();
    let fields_blocked = previewing || submitting || held || receipt.is_some();
    let retry_preview = Callback::new(move |_: ()| {
        let mut r = preview;
        r.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut r = submit;
        r.restart();
    });
    let reload = Callback::new(move |_: ()| {
        preview_intent.set(None);
        submit_intent.set(None);
        validation.set(None);
        let mut r = preview;
        r.restart();
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_view = Arc::new(view.clone());
    let submit_view = draft_view.clone();
    let mut position_options: Vec<(String, String)> = view
        .positions
        .iter()
        .map(|seen| (seen.id.clone(), seen.title.clone()))
        .collect();
    if position_options.is_empty() {
        position_options.push((String::new(), "No positions".to_owned()));
    }
    let mut manager_options = vec![(String::new(), "None".to_owned())];
    manager_options.extend(
        view.managers
            .iter()
            .map(|seen| (seen.id.clone(), seen.name.clone())),
    );
    let position_now = position_id.read().clone();
    let manager_now = manager_person_id.read().clone();
    let effective_now = effective_text.read().clone();
    let timezone_now = timezone.read().clone();
    let reason_now = reason.read().clone();
    let can_submit = preview_done.as_ref().is_some_and(|seen| seen.ready)
        && view.can_submit_placement
        && preview_intent.read().is_some();
    let submit_preview = preview_done.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Prepare placement",
            h3 { class: "proj-h3", "Prepare placement" }
            p { class: "proj-muted", "Previews the exact placement first. Submit uses the preview token for this reviewed worker only; the server re-checks HR authority, purchase and blockers." }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Placement submitted" }
                    p { class: "proj-muted", "Placement {done.id} is {done.status} (version {done.version}). Reload the worker status to review it." }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload worker status"
                    }
                }
            }
            if let Some(error) = &preview_error {
                {fail_block(error, retry_preview)}
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_submit, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload worker status"
                }
            }
            if let Some(done) = &preview_done {
                div { class: "proj-empty", role: "status",
                    if done.ready {
                        p { class: "proj-empty-title", "Placement ready to submit" }
                        p { class: "proj-muted", "No blockers. Submit sends this exact previewed placement." }
                    }
                    if !done.ready {
                        p { class: "proj-empty-title", "Placement has blockers" }
                        p { class: "proj-muted", "{done.blockers.join(\" · \")}" }
                        button {
                            class: "proj-btn proj-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Edit placement"
                        }
                    }
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                span { class: "proj-label", "Position" }
                WorkerOptionTabs {
                    options: position_options,
                    selected: position_now.clone(),
                    label: "Placement positions".to_owned(),
                    disabled: fields_blocked,
                    on_pick: Callback::new(move |value: String| position_id.set(value)),
                }
                span { class: "proj-label", "Manager" }
                WorkerOptionTabs {
                    options: manager_options,
                    selected: manager_now.clone(),
                    label: "Placement managers".to_owned(),
                    disabled: fields_blocked,
                    on_pick: Callback::new(move |value: String| manager_person_id.set(value)),
                }
                label { class: "proj-label", r#for: "worker-placement-effective", "Effective time (milliseconds since epoch)" }
                input {
                    id: "worker-placement-effective",
                    class: "proj-input",
                    r#type: "number",
                    value: "{effective_now}",
                    disabled: fields_blocked,
                    oninput: move |event| effective_text.set(event.value()),
                }
                label { class: "proj-label", r#for: "worker-placement-timezone", "Timezone" }
                input {
                    id: "worker-placement-timezone",
                    class: "proj-input",
                    value: "{timezone_now}",
                    disabled: fields_blocked,
                    oninput: move |event| timezone.set(event.value()),
                }
                label { class: "proj-label", r#for: "worker-placement-reason", "Reason" }
                textarea {
                    id: "worker-placement-reason",
                    class: "proj-input",
                    value: "{reason_now}",
                    disabled: fields_blocked,
                    oninput: move |event| reason.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if preview_intent.read().is_some() {
                            let mut r = preview;
                            r.restart();
                            return;
                        }
                        let effective_at = effective_text.read().clone().trim().parse::<i64>().unwrap_or(0);
                        match placement_draft(
                            &draft_view,
                            &position_id.read().clone(),
                            &manager_person_id.read().clone(),
                            effective_at,
                            &timezone.read().clone(),
                            &reason.read().clone(),
                        ) {
                            Ok(draft) => {
                                validation.set(None);
                                preview_intent.set(Some(draft));
                                let mut r = preview;
                                r.restart();
                            }
                            Err(message) => validation.set(Some(message)),
                        }
                    },
                    if previewing { "Previewing…" } else { "Preview placement" }
                }
                if can_submit {
                    button {
                        class: "proj-btn",
                        type: "button",
                        disabled: submitting || receipt.is_some(),
                        onclick: move |_| {
                            if submit_intent.read().is_some() {
                                let mut s = submit;
                                s.restart();
                                return;
                            }
                            let held_view = submit_view.clone();
                            let held_preview = submit_preview.clone();
                            let held_draft = preview_intent.read().clone();
                            match (held_preview, held_draft) {
                                (Some(done), Some(draft)) => {
                                    match submit_placement_draft(&held_view, &done, &draft) {
                                        Ok(next) => {
                                            validation.set(None);
                                            submit_intent.set(Some(next));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        Err(message) => validation.set(Some(message)),
                                    }
                                }
                                _ => validation.set(Some("Preview the exact current placement before submitting.".to_owned())),
                            }
                        },
                        if submitting { "Submitting…" } else { "Submit placement" }
                    }
                }
            }
        }
    }
}

#[component]
fn ActualsPanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    on_saved: Callback<()>,
) -> Element {
    Actuals(port.0, project_id, project_state, on_saved)
}

#[allow(non_snake_case)]
fn Actuals(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    on_saved: Callback<()>,
) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want_logs = project_id.clone();
    let logs = use_resource(move || {
        let p = bound.read().clone();
        let want_logs = want_logs.clone();
        async move {
            if want_logs.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_work_logs(&want_logs).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_costs = project_id.clone();
    let costs = use_resource(move || {
        let p = bound.read().clone();
        let want_costs = want_costs.clone();
        async move {
            if want_costs.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_cost_allocations(&want_costs).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_sources = project_id.clone();
    let sources = use_resource(move || {
        let p = bound.read().clone();
        let want_sources = want_sources.clone();
        async move {
            if want_sources.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_cost_sources(&want_sources).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_record = project_id.clone();
    let record = use_resource(move || {
        let p = bound.read().clone();
        let want_record = want_record.clone();
        async move {
            if want_record.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project(&want_record).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let mut picked_log = use_signal(|| None::<String>);
    let mut picked_cost = use_signal(|| None::<String>);
    let mut picked_source = use_signal(|| None::<String>);
    let got_record = record.read();
    let got_logs = logs.read();
    let got_costs = costs.read();
    let got_sources = sources.read();
    let want_log = picked_log.read().clone();
    let want_cost = picked_cost.read().clone();
    let want_source = picked_source.read().clone();
    let retry_logs = Callback::new(move |_: ()| {
        let mut r = logs;
        r.restart();
    });
    let retry_costs = Callback::new(move |_: ()| {
        let mut r = costs;
        r.restart();
    });
    let retry_sources = Callback::new(move |_: ()| {
        let mut r = sources;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let reload_actuals = Callback::new(move |_: ()| {
        let mut l = logs;
        l.restart();
        let mut c = costs;
        c.restart();
        let mut s = sources;
        s.restart();
        let mut r = record;
        r.restart();
        on_saved.call(());
    });
    let record_error = match (*got_record).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let record_fail_visible = section_fail_visible((*got_record).as_ref());
    let time_denied = list_denied((*got_logs).as_ref());
    let costs_denied = list_denied((*got_costs).as_ref());
    let sources_denied = list_denied((*got_sources).as_ref());
    let show_logs = work_logs_visible(
        &project_id,
        (*got_record).as_ref(),
        (*got_logs).as_ref(),
    );
    let show_costs = cost_allocations_visible(
        &project_id,
        (*got_record).as_ref(),
        (*got_costs).as_ref(),
    );
    let show_sources = cost_sources_visible(
        &project_id,
        (*got_record).as_ref(),
        (*got_sources).as_ref(),
    );
    let record_ok = project_record_visible(&project_id, (*got_record).as_ref());
    let project_version = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => project.version,
        _ => 0,
    };
    let log_items = match (*got_logs).as_ref() {
        Some(Ok(page)) if show_logs => page.items.clone(),
        _ => Vec::new(),
    };
    rsx! {
        div {
            if record_fail_visible {
                if let Some(error) = &record_error {
                    {fail_block(error, retry_record)}
                }
            }
            if time_denied {
                p { class: "proj-muted", role: "status", "{TIME_LOCKED_TEXT}" }
            }
            if show_logs {
            WorkLogSavePanel {
                key: "log-new-{project_id}",
                port: EditorPort(port.clone()),
                project_id: project_id.clone(),
                project_state: project_state.clone(),
                logs: log_items.clone(),
                on_saved: reload_actuals,
            }
            }
            h3 { class: "proj-h3", "Time entries" }
            match view((*got_logs).as_ref()) {
                View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                View::Fail(error) => rsx! {
                    if section_fail_visible((*got_logs).as_ref()) {
                        {fail_block(error, retry_logs)}
                    }
                },
                View::Ready(page) => rsx! {
                    if show_logs {
                    if page.items.is_empty() {
                        div { class: "proj-empty",
                            p { class: "proj-empty-title", "No time entries yet" }
                            p { class: "proj-muted", "Logged time will appear here as soon as it is submitted." }
                        }
                    }
                    p { class: "proj-muted", role: "status", "{actuals_work_log_totals_line(page)}" }
                    div { class: "proj-rows",
                        for row in work_log_rows(page) {
                            button {
                                key: "{row.id}",
                                class: if want_log.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                aria_pressed: if want_log.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| picked_log.set(Some(row.id.clone())),
                                span {
                                    span { class: "proj-row-title", "{row.title}" }
                                    span { class: "proj-row-sub", "{row.sub}" }
                                }
                            }
                        }
                    }
                    if let Some(id) = &want_log {
                        match find_work_log(page, id) {
                            Some(log) => rsx! {
                                div { key: "log-{log.id}-v{log.version}-{log.state}",
                                    {work_log_detail(log)}
                                    if log.project_id == project_id {
                                    WorkLogDecidePanel {
                                        port: EditorPort(port.clone()),
                                        project_id: project_id.clone(),
                                        log: log.clone(),
                                        on_saved: reload_actuals,
                                    }
                                    }
                                    if log_revisable(log) && log.project_id == project_id {
                                        WorkLogRevisePanel {
                                            port: EditorPort(port.clone()),
                                            project_id: project_id.clone(),
                                            project_state: project_state.clone(),
                                            log: log.clone(),
                                            on_saved: reload_actuals,
                                        }
                                    }
                                }
                            },
                            None => not_found("Time entry not found"),
                        }
                    }
                    }
                },
            }
            h3 { class: "proj-h3", "Cost allocations" }
            if costs_denied {
                p { class: "proj-muted", role: "status", "{COST_LOCKED_TEXT}" }
            }
            if !costs_denied {
                p { class: "proj-muted", "Cost actuals need the finance read permission. Without it the server refuses the list." }
            }
            match view((*got_costs).as_ref()) {
                View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                View::Fail(error) => rsx! {
                    if section_fail_visible((*got_costs).as_ref()) {
                        {fail_block(error, retry_costs)}
                    }
                },
                View::Ready(page) => rsx! {
                    if show_costs {
                    if page.items.is_empty() {
                        div { class: "proj-empty",
                            p { class: "proj-empty-title", "No cost allocations yet" }
                            p { class: "proj-muted", "Allocated costs will appear here as soon as they arrive." }
                        }
                    }
                    p { class: "proj-muted", role: "status", "{actuals_cost_totals_line(page)}" }
                    div { class: "proj-rows",
                        for row in cost_rows(page) {
                            button {
                                key: "{row.id}",
                                class: if want_cost.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                aria_pressed: if want_cost.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| picked_cost.set(Some(row.id.clone())),
                                span {
                                    span { class: "proj-row-title", "{row.title}" }
                                    span { class: "proj-row-sub", "{row.sub}" }
                                }
                            }
                        }
                    }
                    if let Some(id) = &want_cost {
                        match find_cost(page, id) {
                            Some(alloc) => rsx! {
                                div { key: "cost-{alloc.id}-v{alloc.version}-{alloc.state}",
                                    {cost_allocation_detail(alloc)}
                                    if alloc.project_id == project_id {
                                    CostDecidePanel {
                                        port: EditorPort(port.clone()),
                                        project_id: project_id.clone(),
                                        alloc: alloc.clone(),
                                        on_saved: reload_actuals,
                                    }
                                    }
                                    if cost_revisable(alloc) && alloc.project_id == project_id {
                                        CostRevisePanel {
                                            port: EditorPort(port.clone()),
                                            project_id: project_id.clone(),
                                            project_state: project_state.clone(),
                                            project_version,
                                            alloc: alloc.clone(),
                                            on_saved: reload_actuals,
                                        }
                                    }
                                }
                            },
                            None => not_found("Cost allocation not found"),
                        }
                    }
                    }
                },
            }
            h3 { class: "proj-h3", "Posted expense lines" }
            if sources_denied {
                p { class: "proj-muted", role: "status", "{SOURCE_LOCKED_TEXT}" }
            }
            if !sources_denied {
                p { class: "proj-muted", "Posted finance expense lines with an unallocated balance. Allocating needs the finance write permission; the server refuses without it." }
            }
            match view((*got_sources).as_ref()) {
                View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                View::Fail(error) => rsx! {
                    if section_fail_visible((*got_sources).as_ref()) {
                        {fail_block(error, retry_sources)}
                    }
                },
                View::Ready(page) => rsx! {
                    if show_sources {
                    if page.items.is_empty() {
                        div { class: "proj-empty",
                            p { class: "proj-empty-title", "No posted expense lines" }
                            p { class: "proj-muted", "Posted expense lines with a remaining balance will appear here." }
                        }
                    }
                    div { class: "proj-rows",
                        for row in cost_source_rows(page) {
                            button {
                                key: "{row.id}",
                                class: if want_source.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                aria_pressed: if want_source.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| picked_source.set(Some(row.id.clone())),
                                span {
                                    span { class: "proj-row-title", "{row.title}" }
                                    span { class: "proj-row-sub", "{row.sub}" }
                                }
                            }
                        }
                    }
                    if let Some(id) = &want_source {
                        match find_cost_source(page, id) {
                            Some(source) => rsx! {
                                div { key: "source-{source.source_line_id}",
                                    {cost_source_detail(source)}
                                    CostCreatePanel {
                                        key: "cost-new-{source.source_line_id}",
                                        port: EditorPort(port.clone()),
                                        project_id: project_id.clone(),
                                        project_state: project_state.clone(),
                                        source: source.clone(),
                                        on_saved: reload_actuals,
                                    }
                                }
                            },
                            None => not_found("Posted expense line not found"),
                        }
                    }
                    }
                },
            }
        }
    }
}

pub fn ProjectsHome(port: Arc<dyn ProjectsPort>, holding_slug: String) -> Element {
    let mut picked_milestone = use_signal(|| None::<String>);
    let mut picked_member = use_signal(|| None::<String>);
    let mut created = use_signal(|| None::<String>);
    let mut bound = use_signal(|| port.clone());
    let mut seen = use_signal(|| format!("{}\u{1f}{}", holding_slug, port.scope_stamp()));
    let now = format!("{}\u{1f}{}", holding_slug, port.scope_stamp());
    if *seen.read() != now {
        seen.set(now);
        bound.set(port.clone());
        picked_milestone.set(None);
        picked_member.set(None);
        created.set(None);
    } else if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let projects = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.list_projects().await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let milestones = use_resource(move || {
        let p = bound.read().clone();
        let projects = projects;
        let created_pick = created;
        async move {
            let stamp = p.scope_stamp();
            let got = projects.read();
            let created_now = created_pick.read().clone();
            match (*got).as_ref() {
                Some(Ok(page)) => match home_project_id(created_now.as_deref(), page) {
                    Some(project_id) => {
                        let outcome = p.list_milestones(&project_id).await;
                        stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                    }
                    None => Ok(MilestonePage { items: Vec::new() }),
                },
                Some(Err(error)) => Err(error.clone()),
                None => Ok(MilestonePage { items: Vec::new() }),
            }
        }
    });
    let members = use_resource(move || {
        let p = bound.read().clone();
        let projects = projects;
        let created_pick = created;
        async move {
            let stamp = p.scope_stamp();
            let got = projects.read();
            let created_now = created_pick.read().clone();
            match (*got).as_ref() {
                Some(Ok(page)) => match home_project_id(created_now.as_deref(), page) {
                    Some(project_id) => {
                        let outcome = p.list_members(&project_id).await;
                        stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                    }
                    None => Ok(MemberPage { items: Vec::new() }),
                },
                Some(Err(error)) => Err(error.clone()),
                None => Ok(MemberPage { items: Vec::new() }),
            }
        }
    });
    let record = use_resource(move || {
        let p = bound.read().clone();
        let projects = projects;
        let created_pick = created;
        async move {
            let stamp = p.scope_stamp();
            let got = projects.read();
            let created_now = created_pick.read().clone();
            match (*got).as_ref() {
                Some(Ok(page)) => match home_project_id(created_now.as_deref(), page) {
                    Some(project_id) => {
                        let outcome = p.get_project(&project_id).await;
                        stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                    }
                    None => Ok(None),
                },
                Some(Err(error)) => Err(error.clone()),
                None => Ok(None),
            }
        }
    });
    let access = use_resource(move || {
        let p = bound.read().clone();
        let projects = projects;
        let created_pick = created;
        async move {
            let stamp = p.scope_stamp();
            let got = projects.read();
            let created_now = created_pick.read().clone();
            match (*got).as_ref() {
                Some(Ok(page)) => match home_project_id(created_now.as_deref(), page) {
                    Some(project_id) => {
                        let outcome = p.project_access(&project_id).await.map(Some);
                        stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                    }
                    None => Ok(None),
                },
                Some(Err(error)) => Err(error.clone()),
                None => Ok(None),
            }
        }
    });
    let got_projects = projects.read();
    let projects_waiting = (*got_projects).is_none();
    let (proj_value, proj_caption) = tile(
        view((*got_projects).as_ref()),
        false,
        |page: &ProjectPage| (page.items.len(), "Visible projects".to_owned()),
    );
    let got_record = record.read();
    let created_now = created.read().clone();
    let want_first = match (*got_projects).as_ref() {
        Some(Ok(page)) => home_project_id(created_now.as_deref(), page),
        _ => None,
    };
    let detail_heading = if created_now.is_some() {
        "New project"
    } else {
        "First project"
    };
    let detail_lower = detail_heading.to_lowercase();
    let open_href = match &want_first {
        Some(id) => record_href(&holding_slug, id, (*got_record).as_ref()),
        None => None,
    };
    let work_breakdown_href = match &want_first {
        Some(id) => wbs_href(&holding_slug, id, (*got_record).as_ref()),
        None => None,
    };
    let record_ok = match &want_first {
        Some(id) => project_record_visible(id, (*got_record).as_ref()),
        None => false,
    };
    let owner_id = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => Some(project.owner.clone()),
        _ => None,
    };
    let project_state = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => Some(project.state.clone()),
        _ => None,
    };
    let got_milestones = milestones.read();
    let show_milestones = match &want_first {
        Some(id) => milestones_visible(id, (*got_record).as_ref(), (*got_milestones).as_ref()),
        None => false,
    };
    let show_members = record_ok;
    let (mile_value, mile_caption) = tile(
        view((*got_milestones).as_ref()),
        projects_waiting || !show_milestones,
        |page: &MilestonePage| (page.items.len(), format!("Milestones in {detail_lower}")),
    );
    let got_members = members.read();
    let (member_value, member_caption) = tile(
        view((*got_members).as_ref()),
        projects_waiting || !show_members,
        |page: &MemberPage| (page.items.len(), format!("Members in {detail_lower}")),
    );
    let want_milestone = picked_milestone.read().clone();
    let want_milestone = if show_milestones {
        want_milestone
    } else {
        None
    };
    let want_member = picked_member.read().clone();
    let want_member = if show_members { want_member } else { None };
    let retry_milestones = Callback::new(move |_: ()| {
        let mut r = milestones;
        r.restart();
    });
    let retry_members = Callback::new(move |_: ()| {
        let mut r = members;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let first_project_id_value = match (*got_projects).as_ref() {
        Some(Ok(page)) => home_project_id(created_now.as_deref(), page),
        _ => None,
    };
    let (roster_ids, roster_ready) = match (*got_members).as_ref() {
        Some(Ok(page)) => (
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };
    let roster_ready = roster_ready && record_ok;
    let roster_ids = if record_ok { roster_ids } else { Vec::new() };
    let roster_key = format!("{}-{}", roster_ready, roster_ids.join(","));
    let got_access = access.read();
    let can_write = match (*got_access).as_ref() {
        Some(Ok(Some(found))) => Some(found.can_write),
        _ => None,
    };
    let edit_denied = project_edit_denied(
        can_write,
        (*got_members).as_ref(),
        (*got_record).as_ref(),
    ) || revoked_access((*got_access).as_ref());
    let reload_home = Callback::new(move |_: ()| {
        let mut p = projects;
        p.restart();
        let mut m = milestones;
        m.restart();
        let mut mb = members;
        mb.restart();
        let mut r = record;
        r.restart();
        let mut a = access;
        a.restart();
    });
    let created_slug = holding_slug.clone();
    let open_created = Callback::new(move |id: String| {
        if project_link(&created_slug, &id).is_some() {
            created.set(Some(id));
        }
        reload_home.call(());
    });
    let reload_home_saved = Callback::new(move |_: Option<SaveReceipt>| reload_home.call(()));
    let reload_home_milestones = Callback::new(move |_: ()| {
        let mut p = projects;
        p.restart();
        let mut m = milestones;
        m.restart();
        let mut mb = members;
        mb.restart();
        let mut r = record;
        r.restart();
    });
    let root_ok = root_entry_href(&holding_slug, (*got_projects).as_ref()).is_some();
    match root_gate(&holding_slug, (*got_projects).as_ref()) {
        RootGate::Fail(error) => {
            return rsx! {
                div { class: "proj-root",
                    style { "{CSS}" }
                    {head("Projects home", &holding_slug)}
                    section { class: "proj-card", aria_label: "Projects",
                        {fail_block(error, reload_home)}
                    }
                }
            };
        }
        RootGate::Unavailable => {
            return rsx! {
                div { class: "proj-root",
                    style { "{CSS}" }
                    {head("Projects home", &holding_slug)}
                    section { class: "proj-card", aria_label: "Projects unavailable",
                        {root_block(root_unavailable_error((*got_projects).as_ref()), reload_home)}
                    }
                }
            };
        }
        RootGate::Show => {}
    }
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Projects home", &holding_slug)}
            section { class: "proj-tiles", aria_label: "Projects summary",
                div { class: "proj-tile",
                    span { class: "proj-tile-label", "Projects" }
                    span { class: "proj-tile-value", "{proj_value}" }
                    span { class: "proj-tile-caption", "{proj_caption}" }
                }
                div { class: "proj-tile",
                    span { class: "proj-tile-label", "Milestones" }
                    span { class: "proj-tile-value", "{mile_value}" }
                    span { class: "proj-tile-caption", "{mile_caption}" }
                }
                div { class: "proj-tile",
                    span { class: "proj-tile-label", "Members" }
                    span { class: "proj-tile-value", "{member_value}" }
                    span { class: "proj-tile-caption", "{member_caption}" }
                }
            }
            if root_ok {
            section { class: "proj-card", aria_label: "New project",
                ProjectCreatePanel {
                    key: "new-project-{port.scope_stamp()}",
                    port: EditorPort(port.clone()),
                    on_saved: open_created,
                }
            }
            }
            if first_project_id_value.is_some() {
                section { class: "proj-card", aria_label: "{detail_heading}",
                    h2 { class: "proj-h2", "{detail_heading}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(project)) => rsx! {
                            if record_ok {
                            {project_detail(project)}
                            if let Some(href) = &open_href {
                                a { class: "proj-btn", href: "{href}", "Open project record" }
                            }
                            if let Some(href) = &work_breakdown_href {
                                a { class: "proj-btn", href: "{href}", "Open work breakdown" }
                            }
                            if edit_denied {
                                p { class: "proj-muted", role: "status", "{EDIT_LOCKED_TEXT}" }
                            }
                            if !edit_denied {
                                ProjectEditorPanel {
                                    key: "edit-{project.id}-v{project.version}-{roster_key}-{port.scope_stamp()}",
                                    port: EditorPort(port.clone()),
                                    project: project.clone(),
                                    members: roster_ids.clone(),
                                    members_ready: roster_ready,
                                    on_saved: reload_home_saved,
                                }
                            }
                            }
                            if !record_ok {
                                {not_found("Project not found")}
                            }
                        },
                        View::Ready(None) => not_found("Project not found"),
                    }
                }
            }
            section { class: "proj-card", aria_label: "Milestones in {detail_lower}",
                h2 { class: "proj-h2", "Milestones in {detail_lower}" }
                if projects_waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if !projects_waiting {
                    match view((*got_milestones).as_ref()) {
                        View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_milestones),
                        View::Ready(page) => rsx! {
                            if page.items.is_empty() {
                                div { class: "proj-empty",
                                    p { class: "proj-empty-title", "No milestones yet" }
                                    p { class: "proj-muted", "New milestones will appear here as soon as they arrive." }
                                }
                            }
                            if show_milestones {
                            div { class: "proj-rows",
                                for row in milestone_rows(page) {
                                    button {
                                        key: "{row.id}",
                                        class: if want_milestone.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                        aria_pressed: if want_milestone.as_ref() == Some(&row.id) { "true" } else { "false" },
                                        onclick: move |_| picked_milestone.set(Some(row.id.clone())),
                                        span {
                                            span { class: "proj-row-title", "{row.title}" }
                                            span { class: "proj-row-sub", "{row.sub}" }
                                        }
                                    }
                                }
                            }
                            }
                            if let Some(id) = &want_milestone {
                                match find_milestone(page, id) {
                                    Some(milestone) => rsx! {
                                        div { key: "mile-{milestone.id}-v{milestone.version}-{milestone.state}",
                                            {milestone_detail(milestone)}
                                            if edit_denied {
                                                p { class: "proj-muted", role: "status", "{MILESTONE_LOCKED_TEXT}" }
                                            }
                                            if !edit_denied {
                                                MilestoneTransitionPanel {
                                                    port: EditorPort(port.clone()),
                                                    project_id: milestone.project_id.clone(),
                                                    project_state: project_state.clone(),
                                                    milestone: milestone.clone(),
                                                    on_saved: reload_home_milestones,
                                                }
                                            }
                                            if !edit_denied {
                                                MilestoneRevisePanel {
                                                    port: EditorPort(port.clone()),
                                                    project_id: milestone.project_id.clone(),
                                                    project_state: project_state.clone(),
                                                    owner_id: owner_id.clone(),
                                                    members: roster_ids.clone(),
                                                    members_ready: roster_ready,
                                                    milestone: milestone.clone(),
                                                    milestones: page.items.clone(),
                                                    on_saved: reload_home_milestones,
                                                }
                                            }
                                        }
                                    },
                                    None => not_found("Milestone not found"),
                                }
                            }
                        },
                    }
                }
            }
            if let Some(project_id) = &first_project_id_value {
                section { class: "proj-card", aria_label: "Add milestone",
                    h2 { class: "proj-h2", "Add milestone" }
                    if edit_denied {
                        p { class: "proj-muted", role: "status", "{MILESTONE_LOCKED_TEXT}" }
                    }
                    if !edit_denied && show_milestones {
                        MilestoneCreatePanel {
                            key: "mile-new-{project_id}-{roster_key}",
                            port: EditorPort(port.clone()),
                            project_id: project_id.clone(),
                            project_state: project_state.clone(),
                            owner_id: owner_id.clone(),
                            members: roster_ids.clone(),
                            members_ready: roster_ready,
                            milestones: (*got_milestones).as_ref().and_then(|found| found.as_ref().ok()).map(|found| found.items.clone()).unwrap_or_default(),
                            on_saved: reload_home_milestones,
                        }
                    }
                }
            }
            section { class: "proj-card", aria_label: "First project members",
                h2 { class: "proj-h2", "Members in first project" }
                if projects_waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if !projects_waiting {
                    match view((*got_members).as_ref()) {
                        View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_members),
                        View::Ready(page) => rsx! {
                            if page.items.is_empty() {
                                div { class: "proj-empty",
                                    p { class: "proj-empty-title", "No members yet" }
                                    p { class: "proj-muted", "Members will appear here as soon as they join the project." }
                                }
                            }
                            if show_members {
                            div { class: "proj-rows",
                                for row in member_rows(page) {
                                    button {
                                        key: "{row.id}",
                                        class: if want_member.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                        aria_pressed: if want_member.as_ref() == Some(&row.id) { "true" } else { "false" },
                                        onclick: move |_| picked_member.set(Some(row.id.clone())),
                                        span {
                                            span { class: "proj-row-title", "{row.title}" }
                                            span { class: "proj-row-sub", "{row.sub}" }
                                        }
                                    }
                                }
                            }
                            }
                            if let Some(id) = &want_member {
                                match find_member(page, id) {
                                    Some(member) => member_detail(member, owner_id.as_deref()),
                                    None => not_found("Member not found"),
                                }
                            }
                        },
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectList(port: Arc<dyn ProjectsPort>, holding_slug: String) -> Element {
    let mut bound = use_signal(|| port.clone());
    let mut seen = use_signal(|| format!("{}\u{1f}{}", holding_slug, port.scope_stamp()));
    let now = format!("{}\u{1f}{}", holding_slug, port.scope_stamp());
    let scope_changed = *seen.read() != now;
    if scope_changed {
        seen.set(now);
        bound.set(port.clone());
    } else if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let mut search_text = use_signal(String::new);
    let mut search_act = use_signal(|| None::<String>);
    let list = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let query = search_act.read().clone().unwrap_or_default();
            let outcome = p.search_projects(&query).await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let record_slug = holding_slug.clone();
    let record = use_resource(move || {
        let p = bound.read().clone();
        let slug = record_slug.clone();
        async move {
            let stamp = p.scope_stamp();
            let want = picked.read().clone();
            match want {
                Some(id) => {
                    let Some(link) = project_link(&slug, &id) else {
                        return Err(ProjectsError::Invalid("project id is required".to_owned()));
                    };
                    let outcome = open_record(&*p, &link).await;
                    stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                }
                None => Ok(None),
            }
        }
    });
    let milestones = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            match picked.read().clone() {
                Some(id) => {
                    let outcome = p.list_milestones(&id).await;
                    stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                }
                None => Ok(MilestonePage { items: Vec::new() }),
            }
        }
    });
    let members = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            match picked.read().clone() {
                Some(id) => {
                    let outcome = p.list_members(&id).await;
                    stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                }
                None => Ok(MemberPage { items: Vec::new() }),
            }
        }
    });
    let access = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let want = picked.read().clone().unwrap_or_default();
            let outcome = p.project_access(&want).await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let worker_startup = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.get_worker_startup(&WorkerSelection::default()).await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let mut tab = use_signal(|| "details".to_owned());
    let mut picked_milestone = use_signal(|| None::<String>);
    let mut picked_member = use_signal(|| None::<String>);
    if scope_changed {
        picked.set(None);
        picked_milestone.set(None);
        picked_member.set(None);
        tab.set("details".to_owned());
    }
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (project_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let search_now = search_text.read().clone();
    let filtering = search_act
        .read()
        .as_ref()
        .is_some_and(|query| !query.is_empty());
    let linked_rows: Vec<(Row, Option<ProjectLink>)> = rows
        .iter()
        .cloned()
        .map(|row| {
            let link = project_link(&holding_slug, &row.id);
            (row, link)
        })
        .collect();
    let want = picked.read().clone();
    let got_record = record.read();
    let record_ok = match &want {
        Some(id) => project_record_visible(id, (*got_record).as_ref()),
        None => false,
    };
    let open_href = match &want {
        Some(id) => record_href(&holding_slug, id, (*got_record).as_ref()),
        None => None,
    };
    let work_breakdown_href = match &want {
        Some(id) => wbs_href(&holding_slug, id, (*got_record).as_ref()),
        None => None,
    };
    let owner_id = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => Some(project.owner.clone()),
        _ => None,
    };
    let project_state = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => Some(project.state.clone()),
        _ => None,
    };
    let got_milestones = milestones.read();
    let got_members = members.read();
    let show_milestones = match &want {
        Some(id) => milestones_visible(id, (*got_record).as_ref(), (*got_milestones).as_ref()),
        None => false,
    };
    let show_members = record_ok;
    let current_tab = tab.read().clone();
    let want_milestone = picked_milestone.read().clone();
    let want_milestone = if show_milestones {
        want_milestone
    } else {
        None
    };
    let want_member = picked_member.read().clone();
    let want_member = if show_members { want_member } else { None };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_milestones = Callback::new(move |_: ()| {
        let mut r = milestones;
        r.restart();
    });
    let retry_members = Callback::new(move |_: ()| {
        let mut r = members;
        r.restart();
    });
    let submit_search = Callback::new(move |_: ()| {
        search_act.set(Some(js_trim(&search_text.read().clone()).to_owned()));
        picked.set(None);
        picked_milestone.set(None);
        picked_member.set(None);
        tab.set("details".to_owned());
        let mut l = list;
        l.restart();
    });
    let clear_search = Callback::new(move |_: ()| {
        search_text.set(String::new());
        search_act.set(None);
        picked.set(None);
        picked_milestone.set(None);
        picked_member.set(None);
        tab.set("details".to_owned());
        let mut l = list;
        l.restart();
    });
    let (roster_ids, roster_ready) = match (*got_members).as_ref() {
        Some(Ok(page)) => (
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };
    let roster_ready = roster_ready && record_ok;
    let roster_ids = if record_ok { roster_ids } else { Vec::new() };
    let roster_key = format!("{}-{}", roster_ready, roster_ids.join(","));
    let got_access = access.read();
    let edit_denied = project_edit_denied(
        access_write((*got_access).as_ref()),
        (*got_members).as_ref(),
        (*got_record).as_ref(),
    ) || revoked_access((*got_access).as_ref());
    let reload_project = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut m = members;
        m.restart();
        let mut a = access;
        a.restart();
    });
    let reload_stamp = bound.read().scope_stamp();
    let reread_port = port.clone();
    let reload_project_members = Callback::new(move |_: Option<SaveReceipt>| {
        if bound.read().scope_stamp() != reread_port.scope_stamp() {
            bound.set(reread_port.clone());
            picked.set(None);
            picked_milestone.set(None);
            picked_member.set(None);
        }
        if detail_reload_bind_ok(&reload_stamp, &bound.read().scope_stamp()) {
            if let Some(next) = members_tab_after_saved_reload(picked.read().is_some()) {
                tab.set(next.to_owned());
            }
        }
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut m = members;
        m.restart();
        let mut a = access;
        a.restart();
    });
    let created_slug = holding_slug.clone();
    let open_created = Callback::new(move |id: String| {
        if project_link(&created_slug, &id).is_some() {
            picked.set(Some(id));
            picked_milestone.set(None);
            picked_member.set(None);
            tab.set("details".to_owned());
        }
        reload_project.call(());
        let mut ms = milestones;
        ms.restart();
    });
    let reload_milestones = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut ms = milestones;
        ms.restart();
    });
    let got_worker_startup = worker_startup.read();
    let prepare_href = worker_prepare_href(&holding_slug, (*got_worker_startup).as_ref());
    let root_ok = root_entry_href(&holding_slug, (*got).as_ref()).is_some();
    match root_gate(&holding_slug, (*got).as_ref()) {
        RootGate::Fail(error) => {
            return rsx! {
                div { class: "proj-root",
                    style { "{CSS}" }
                    {head("Projects", &holding_slug)}
                    section { class: "proj-card", aria_label: "Projects",
                        {fail_block(error, retry_list)}
                    }
                }
            };
        }
        RootGate::Unavailable => {
            return rsx! {
                div { class: "proj-root",
                    style { "{CSS}" }
                    {head("Projects", &holding_slug)}
                    section { class: "proj-card", aria_label: "Projects unavailable",
                        {root_block(root_unavailable_error((*got).as_ref()), retry_list)}
                    }
                }
            };
        }
        RootGate::Show => {}
    }
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Projects", &holding_slug)}
            section { class: "proj-card", aria_label: "Projects",
                h2 { class: "proj-h2", "Projects" }
                div { class: "proj-search",
                    label { class: "proj-label", r#for: "proj-search", "Search projects" }
                    input {
                        id: "proj-search",
                        class: "proj-input",
                        r#type: "search",
                        value: "{search_now}",
                        disabled: waiting,
                        oninput: move |event| search_text.set(event.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                event.prevent_default();
                                submit_search.call(());
                            }
                        },
                    }
                    button {
                        class: "proj-btn",
                        r#type: "button",
                        disabled: waiting,
                        onclick: move |_| submit_search.call(()),
                        "Search"
                    }
                    if filtering {
                        button {
                            class: "proj-btn proj-btn-ghost",
                            r#type: "button",
                            disabled: waiting,
                            onclick: move |_| clear_search.call(()),
                            "Clear"
                        }
                    }
                }
                if waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() && filtering {
                    div { class: "proj-empty",
                        p { class: "proj-empty-title", "No projects match your search" }
                        p { class: "proj-muted", "Try a different title, owner or state." }
                    }
                }
                if !waiting && list_error.is_none() && rows.is_empty() && !filtering {
                    div { class: "proj-empty",
                        p { class: "proj-empty-title", "No projects yet" }
                        p { class: "proj-muted", "New projects will appear here as soon as they arrive." }
                    }
                }
                div { class: "proj-rows",
                    for (row, link) in linked_rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(link.clone().map(|link| link.id));
                                picked_milestone.set(None);
                                picked_member.set(None);
                                tab.set("details".to_owned());
                            },
                            span {
                                span { class: "proj-row-title", "{row.title}" }
                                span { class: "proj-row-sub", "{row.sub}" }
                            }
                        }
                    }
                }
            }
            if root_ok {
            section { class: "proj-card", aria_label: "New project",
                ProjectCreatePanel {
                    key: "new-project-{port.scope_stamp()}",
                    port: EditorPort(port.clone()),
                    on_saved: open_created,
                }
            }
            }
            if let Some(href) = &prepare_href {
                p { class: "proj-muted",
                    "Your Company account needs an active worker profile before it can create or join Project work. "
                    a { href: "{href}", "Prepare a Project worker" }
                }
            }
            if let Some(id) = &want {
                section { class: "proj-card", aria_label: "Project record",
                    h2 { class: "proj-h2", "Project {id}" }
                    div { class: "proj-tabs", role: "tablist", aria_label: "Project sections",
                        for name in project_tabs() {
                            button {
                                key: "{name}",
                                id: "{tab_id(name)}",
                                class: if current_tab == name { "proj-tab proj-tab-active" } else { "proj-tab" },
                                role: "tab",
                                aria_selected: if current_tab == name { "true" } else { "false" },
                                aria_controls: "proj-panel-{name}",
                                tabindex: if current_tab == name { "0" } else { "-1" },
                                onclick: move |_| tab.set(name.to_owned()),
                                onkeydown: move |evt| {
                                    let next = match evt.key() {
                                        Key::Named(NamedKey::ArrowRight) => step_tab(name, true),
                                        Key::Named(NamedKey::ArrowLeft) => step_tab(name, false),
                                        Key::Named(NamedKey::Home) => Some("details"),
                                        Key::Named(NamedKey::End) => Some("workers"),
                                        _ => None,
                                    };
                                    if let Some(next) = next {
                                        evt.prevent_default();
                                        tab.set(next.to_owned());
                                        focus_id(&tab_id(next));
                                    }
                                },
                                "{tab_label(name)}"
                            }
                        }
                    }
                    if current_tab == "details" {
                        div { role: "tabpanel", id: "proj-panel-details", aria_labelledby: "{tab_id(&current_tab)}",
                        match view((*got_record).as_ref()) {
                            View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                            View::Fail(error) => fail_block(error, retry_record),
                            View::Ready(Some(project)) => rsx! {
                                if record_ok {
                                {project_detail(project)}
                                if let Some(href) = &open_href {
                                    a { class: "proj-btn", href: "{href}", "Open project record" }
                                }
                                if let Some(href) = &work_breakdown_href {
                                    a { class: "proj-btn", href: "{href}", "Open work breakdown" }
                                }
                                if edit_denied {
                                    p { class: "proj-muted", role: "status", "{EDIT_LOCKED_TEXT}" }
                                }
                                if !edit_denied {
                                    ProjectEditorPanel {
                                        key: "edit-{project.id}-v{project.version}-{roster_key}-{port.scope_stamp()}",
                                        port: EditorPort(port.clone()),
                                        project: project.clone(),
                                        members: roster_ids.clone(),
                                        members_ready: roster_ready,
                                        on_saved: reload_project_members,
                                    }
                                }
                                }
                                if !record_ok {
                                    {not_found("Project not found")}
                                }
                            },
                            View::Ready(None) => not_found("Project not found"),
                        }
                        }
                    }
                    if current_tab == "milestones" {
                        div { role: "tabpanel", id: "proj-panel-milestones", aria_labelledby: "{tab_id(&current_tab)}",
                        match view((*got_milestones).as_ref()) {
                            View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                            View::Fail(error) => fail_block(error, retry_milestones),
                            View::Ready(page) => rsx! {
                                if page.items.is_empty() {
                                    div { class: "proj-empty",
                                        p { class: "proj-empty-title", "No milestones yet" }
                                        p { class: "proj-muted", "New milestones will appear here as soon as they arrive." }
                                    }
                                }
                                if edit_denied {
                                    p { class: "proj-muted", role: "status", "{MILESTONE_LOCKED_TEXT}" }
                                }
                                if show_milestones {
                                div { class: "proj-rows",
                                    for row in milestone_rows(page) {
                                        button {
                                            key: "{row.id}",
                                            class: if want_milestone.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                            aria_pressed: if want_milestone.as_ref() == Some(&row.id) { "true" } else { "false" },
                                            onclick: move |_| picked_milestone.set(Some(row.id.clone())),
                                            span {
                                                span { class: "proj-row-title", "{row.title}" }
                                                span { class: "proj-row-sub", "{row.sub}" }
                                            }
                                        }
                                    }
                                }
                                }
                                if let Some(milestone_id) = &want_milestone {
                                    match find_milestone(page, milestone_id) {
                                        Some(milestone) => rsx! {
                                            div { key: "mile-{milestone.id}-v{milestone.version}-{milestone.state}",
                                                {milestone_detail(milestone)}
                                                if !edit_denied {
                                                    MilestoneTransitionPanel {
                                                        port: EditorPort(port.clone()),
                                                        project_id: milestone.project_id.clone(),
                                                        project_state: project_state.clone(),
                                                        milestone: milestone.clone(),
                                                        on_saved: reload_milestones,
                                                    }
                                                }
                                                if !edit_denied {
                                                    MilestoneRevisePanel {
                                                        port: EditorPort(port.clone()),
                                                        project_id: milestone.project_id.clone(),
                                                        project_state: project_state.clone(),
                                                        owner_id: owner_id.clone(),
                                                        members: roster_ids.clone(),
                                                        members_ready: roster_ready,
                                                        milestone: milestone.clone(),
                                                        milestones: page.items.clone(),
                                                        on_saved: reload_milestones,
                                                    }
                                                }
                                            }
                                        },
                                        None => not_found("Milestone not found"),
                                    }
                                }
                                if !edit_denied && show_milestones {
                                    MilestoneCreatePanel {
                                        key: "mile-new-{id}-{roster_key}",
                                        port: EditorPort(port.clone()),
                                        project_id: id.clone(),
                                        project_state: project_state.clone(),
                                        owner_id: owner_id.clone(),
                                        members: roster_ids.clone(),
                                        members_ready: roster_ready,
                                        milestones: page.items.clone(),
                                        on_saved: reload_milestones,
                                    }
                                }
                            },
                        }
                        }
                    }
                    if current_tab == "members" {
                        div { role: "tabpanel", id: "proj-panel-members", aria_labelledby: "{tab_id(&current_tab)}",
                        match view((*got_members).as_ref()) {
                            View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                            View::Fail(error) => fail_block(error, retry_members),
                            View::Ready(page) => rsx! {
                                if page.items.is_empty() {
                                    div { class: "proj-empty",
                                        p { class: "proj-empty-title", "No members yet" }
                                        p { class: "proj-muted", "Members will appear here as soon as they join the project." }
                                    }
                                }
                                if show_members {
                                div { class: "proj-rows",
                                    for row in member_rows(page) {
                                        button {
                                            key: "{row.id}",
                                            class: if want_member.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                            aria_pressed: if want_member.as_ref() == Some(&row.id) { "true" } else { "false" },
                                            onclick: move |_| picked_member.set(Some(row.id.clone())),
                                            span {
                                                span { class: "proj-row-title", "{row.title}" }
                                                span { class: "proj-row-sub", "{row.sub}" }
                                            }
                                        }
                                    }
                                }
                                }
                                if let Some(member_id) = &want_member {
                                    match find_member(page, member_id) {
                                        Some(member) => member_detail(member, owner_id.as_deref()),
                                        None => not_found("Member not found"),
                                    }
                                }
                            },
                        }
                        }
                    }
                    if current_tab == "tasks" {
                        div { role: "tabpanel", id: "proj-panel-tasks", aria_labelledby: "{tab_id(&current_tab)}",
                            TasksPanel {
                                key: "tasks-{holding_slug}-{id}-{port.scope_stamp()}",
                                port: EditorPort(port.clone()),
                                project_id: id.clone(),
                            }
                        }
                    }
                    if current_tab == "structure" {
                        div { role: "tabpanel", id: "proj-panel-structure", aria_labelledby: "{tab_id(&current_tab)}",
                            StructurePanel {
                                key: "structure-{holding_slug}-{id}-{port.scope_stamp()}",
                                port: EditorPort(port.clone()),
                                project_id: id.clone(),
                            }
                        }
                    }
                    if current_tab == "graph" {
                        div { role: "tabpanel", id: "proj-panel-graph", aria_labelledby: "{tab_id(&current_tab)}",
                            GraphPanel {
                                key: "graph-{holding_slug}-{id}-{port.scope_stamp()}",
                                port: EditorPort(port.clone()),
                                holding_slug: holding_slug.clone(),
                                project_id: id.clone(),
                            }
                        }
                    }
                    if current_tab == "actuals" {
                        div { role: "tabpanel", id: "proj-panel-actuals", aria_labelledby: "{tab_id(&current_tab)}",
                            if record_ok {
                            ActualsPanel {
                                key: "actuals-{holding_slug}-{id}-{port.scope_stamp()}",
                                port: EditorPort(port.clone()),
                                project_id: id.clone(),
                                project_state: project_state.clone(),
                                on_saved: reload_project,
                            }
                            }
                        }
                    }
                    if current_tab == "handoff" {
                        div { role: "tabpanel", id: "proj-panel-handoff", aria_labelledby: "{tab_id(&current_tab)}",
                            HandoffsPanel {
                                key: "handoffs-{holding_slug}-{id}-{port.scope_stamp()}",
                                port: EditorPort(port.clone()),
                                project_id: id.clone(),
                            }
                        }
                    }
                    if current_tab == "documents" {
                        div { role: "tabpanel", id: "proj-panel-documents", aria_labelledby: "{tab_id(&current_tab)}",
                            AttachmentsPanel {
                                key: "attachments-{holding_slug}-{id}-{port.scope_stamp()}",
                                port: EditorPort(port.clone()),
                                holding_slug: holding_slug.clone(),
                                project_id: id.clone(),
                            }
                        }
                    }
                    if current_tab == "workers" {
                        div { role: "tabpanel", id: "proj-panel-workers", aria_labelledby: "{tab_id(&current_tab)}",
                            WorkersPanel {
                                key: "workers-{holding_slug}-{id}-{port.scope_stamp()}",
                                port: EditorPort(port.clone()),
                                person_id: String::new(),
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectRecord(port: Arc<dyn ProjectsPort>, holding_slug: String, id: String) -> Element {
    let mut bound = use_signal(|| port.clone());
    let mut seen = use_signal(|| port.scope_stamp());
    let mut persisted_expect = use_signal(|| None::<(String, i64, String)>);
    let scope_stamp_now = port.scope_stamp();
    let seen_stamp_now = seen.read().clone();
    let scope_changed = detail_scope_changed(&seen_stamp_now, &scope_stamp_now);
    if bound.read().scope_stamp() != scope_stamp_now {
        bound.set(port.clone());
    }
    let want = id.clone();
    let record_slug = holding_slug.clone();
    let mut record = use_resource(move || {
        let p = bound.read().clone();
        let want = want.clone();
        let slug = record_slug.clone();
        async move {
            let stamp = p.scope_stamp();
            let Some(link) = project_link(&slug, &want) else {
                return Err(ProjectsError::Invalid("project id is required".into()));
            };
            let outcome = open_record(&*p, &link).await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let want_members = id.clone();
    let mut members = use_resource(move || {
        let p = bound.read().clone();
        let want_members = want_members.clone();
        async move {
            if want_members.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_members(&want_members).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    if scope_changed {
        seen.set(scope_stamp_now.clone());
        persisted_expect.set(None);
        record.clear();
        members.clear();
    }
    let got = record.read();
    let got_members = members.read();
    let record_ok = project_record_visible(&id, (*got).as_ref());
    let (roster_ids, roster_ready) = match (*got_members).as_ref() {
        Some(Ok(page)) => (
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };
    let roster_ready = roster_ready && record_ok;
    let roster_ids = if record_ok { roster_ids } else { Vec::new() };
    let roster_key = format!("{}-{}", roster_ready, roster_ids.join(","));
    let want_access = id.clone();
    let mut access = use_resource(move || {
        let p = bound.read().clone();
        let want_access = want_access.clone();
        async move {
            if want_access.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.project_access(&want_access).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    if scope_changed {
        access.clear();
    }
    let worker_startup = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.get_worker_startup(&WorkerSelection::default()).await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let got_access = access.read();
    let edit_denied = project_edit_denied(
        access_write((*got_access).as_ref()),
        (*got_members).as_ref(),
        (*got).as_ref(),
    ) || revoked_access((*got_access).as_ref());
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let expect_id = id.clone();
    let reload_stamp = bound.read().scope_stamp();
    let reload_project = Callback::new(move |saved: Option<SaveReceipt>| {
        match saved {
            Some(done)
                if done.id == expect_id
                    && detail_reload_bind_ok(&reload_stamp, &bound.read().scope_stamp()) =>
            {
                persisted_expect.set(Some((
                    done.id.clone(),
                    done.version,
                    bound.read().scope_stamp(),
                )));
                let mut r = record;
                r.clear();
                r.restart();
                let mut m = members;
                m.clear();
                m.restart();
                let mut a = access;
                a.clear();
                a.restart();
            }
            _ => {
                persisted_expect.set(None);
                let mut r = record;
                r.restart();
                let mut m = members;
                m.restart();
                let mut a = access;
                a.restart();
            }
        }
    });
    let reload_version_ok = match (*got).as_ref() {
        Some(Ok(Some(project))) => detail_reload_version_ok(
            persisted_expect.read().as_ref(),
            project,
            &port.scope_stamp(),
        ),
        _ => false,
    };
    let got_worker_startup = worker_startup.read();
    let prepare_href = if record_ok && reload_version_ok {
        worker_prepare_href(&holding_slug, (*got_worker_startup).as_ref())
    } else {
        None
    };
    let back_href = project_record_back_href(&holding_slug, (*got).as_ref());
    let work_breakdown_href = wbs_href(&holding_slug, &id, (*got).as_ref());
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Project", &holding_slug)}
            section { class: "proj-card", aria_label: "Project record",
                if let Some(href) = &back_href {
                    a { class: "proj-muted", href: "{href}", "← Projects" }
                }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(project)) => rsx! {
                        if record_ok {
                        {project_detail(project)}
                        if let Some(href) = &work_breakdown_href {
                            a { class: "proj-btn", href: "{href}", "Open work breakdown" }
                        }
                        if edit_denied {
                            p { class: "proj-muted", role: "status", "{EDIT_LOCKED_TEXT}" }
                        }
                        if !edit_denied && reload_version_ok {
                            ProjectEditorPanel {
                                key: "edit-{project.id}-v{project.version}-{roster_key}-{port.scope_stamp()}",
                                port: EditorPort(port.clone()),
                                project: project.clone(),
                                members: roster_ids.clone(),
                                members_ready: roster_ready,
                                on_saved: reload_project,
                            }
                        }
                        if let Some(href) = &prepare_href {
                            p { class: "proj-muted",
                                "Your Company account needs an active worker profile before it can create or join Project work. "
                                a { href: "{href}", "Prepare a Project worker" }
                            }
                        }
                        }
                        if !record_ok {
                            {not_found("Project not found")}
                        }
                    },
                    View::Ready(None) => not_found("Project not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectRecordSection(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let mut bound = use_signal(|| port.clone());
    let mut seen = use_signal(|| port.scope_stamp());
    let scope_stamp_now = port.scope_stamp();
    let seen_stamp_now = seen.read().clone();
    let scope_changed = detail_scope_changed(&seen_stamp_now, &scope_stamp_now);
    if bound.read().scope_stamp() != scope_stamp_now {
        bound.set(port.clone());
    }
    let known = record_section_of(&section);
    let want = id.clone();
    let record_slug = holding_slug.clone();
    let mut record = use_resource(move || {
        let p = bound.read().clone();
        let want = want.clone();
        let slug = record_slug.clone();
        async move {
            if known.is_none() {
                return Ok::<Option<Project>, ProjectsError>(None);
            }
            let stamp = p.scope_stamp();
            let Some(link) = project_link(&slug, &want) else {
                return Err(ProjectsError::Invalid("project id is required".into()));
            };
            let outcome = open_record(&*p, &link).await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    if scope_changed {
        seen.set(scope_stamp_now.clone());
        record.clear();
    }
    let got = record.read();
    let record_ok = project_record_visible(&id, (*got).as_ref());
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let Some(known) = known else {
        return record_shell(
            &holding_slug,
            project_record_back_href(&holding_slug, (*got).as_ref()),
            record_unavailable(),
        );
    };
    match view((*got).as_ref()) {
        View::Wait => record_shell(
            &holding_slug,
            None,
            rsx! {
                p { class: "proj-muted", "Loading…" }
            },
        ),
        View::Fail(error) if record_denied(error) => {
            record_shell(
                &holding_slug,
                project_record_back_href(&holding_slug, (*got).as_ref()),
                record_unavailable(),
            )
        }
        View::Fail(error) => record_shell(
            &holding_slug,
            project_record_back_href(&holding_slug, (*got).as_ref()),
            fail_block(error, retry),
        ),
        View::Ready(_) if !record_ok => record_shell(
            &holding_slug,
            project_record_back_href(&holding_slug, (*got).as_ref()),
            record_unavailable(),
        ),
        View::Ready(_) => rsx! {
            ProjectRecordSectionPanel {
                key: "record-{known}-{id}-{port.scope_stamp()}",
                port: EditorPort(port.clone()),
                holding_slug: holding_slug.clone(),
                id: id.clone(),
                section: known.to_owned(),
            }
        },
    }
}

#[component]
fn ProjectRecordSectionPanel(
    port: EditorPort,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    match section.as_str() {
        "tasks" => ProjectTasks(port.0, holding_slug, id),
        "structure" => ProjectStructure(port.0, holding_slug, id),
        "actuals" => ProjectActuals(port.0, holding_slug, id),
        "handoff" => ProjectHandoffs(port.0, holding_slug, id),
        "documents" => ProjectAttachments(port.0, holding_slug, id),
        _ => ProjectRecord(port.0, holding_slug, id),
    }
}

#[allow(non_snake_case)]
pub fn MilestoneList(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want_project = project_id.clone();
    let list = use_resource(move || {
        let p = bound.read().clone();
        let want_project = want_project.clone();
        async move {
            if want_project.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_milestones(&want_project).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_members = project_id.clone();
    let members = use_resource(move || {
        let p = bound.read().clone();
        let want_members = want_members.clone();
        async move {
            if want_members.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_members(&want_members).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_record = project_id.clone();
    let record = use_resource(move || {
        let p = bound.read().clone();
        let want_record = want_record.clone();
        async move {
            if want_record.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project(&want_record).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_access = project_id.clone();
    let access = use_resource(move || {
        let p = bound.read().clone();
        let want_access = want_access.clone();
        async move {
            if want_access.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.project_access(&want_access).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = list.read();
    let (page, rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), milestone_rows(page), None),
        View::Fail(error) => (None, Vec::new(), Some(error.clone())),
        View::Wait => (None, Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let picked_milestone = page
        .as_ref()
        .zip(want.as_ref())
        .and_then(|(page, id)| find_milestone(page, id).cloned());
    let got_access = access.read();
    let reload_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        let mut m = members;
        m.restart();
        let mut p = record;
        p.restart();
        let mut a = access;
        a.restart();
    });
    let got_members = members.read();
    let got_record = record.read();
    let record_ok = project_record_visible(&project_id, (*got_record).as_ref());
    let show_milestones = milestones_visible(&project_id, (*got_record).as_ref(), (*got).as_ref());
    let (roster_ids, roster_ready) = match (*got_members).as_ref() {
        Some(Ok(page)) => (
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };
    let roster_ready = roster_ready && record_ok;
    let roster_ids = if record_ok { roster_ids } else { Vec::new() };
    let roster_key = format!("{}-{}", roster_ready, roster_ids.join(","));
    let owner_id = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => Some(project.owner.clone()),
        _ => None,
    };
    let project_state = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => Some(project.state.clone()),
        _ => None,
    };
    let members_error = match (*got_members).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let record_error = match (*got_record).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let retry_members = Callback::new(move |_: ()| {
        let mut r = members;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let edit_denied = project_edit_denied(
        access_write((*got_access).as_ref()),
        (*got_members).as_ref(),
        (*got_record).as_ref(),
    ) || revoked_access((*got_access).as_ref());
    let members_fail_visible = section_fail_visible((*got_members).as_ref());
    let record_fail_visible = section_fail_visible((*got_record).as_ref());
    let rows = if show_milestones { rows } else { Vec::new() };
    let picked_milestone = if show_milestones {
        picked_milestone
    } else {
        None
    };
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Milestones", &holding_slug)}
            section { class: "proj-card", aria_label: "Milestones",
                h2 { class: "proj-h2", "Milestones" }
                if waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && show_milestones && list_error.is_none() && rows.is_empty() {
                    div { class: "proj-empty",
                        p { class: "proj-empty-title", "No milestones yet" }
                        p { class: "proj-muted", "New milestones will appear here as soon as they arrive." }
                    }
                }
                div { class: "proj-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "proj-row-title", "{row.title}" }
                                span { class: "proj-row-sub", "{row.sub}" }
                            }
                        }
                    }
                }
            }
            section { class: "proj-card", aria_label: "Add milestone",
                h2 { class: "proj-h2", "Add milestone" }
                if members_fail_visible {
                    if let Some(error) = &members_error {
                        {fail_block(error, retry_members)}
                    }
                }
                if record_fail_visible {
                    if let Some(error) = &record_error {
                        {fail_block(error, retry_record)}
                    }
                }
                if edit_denied {
                    p { class: "proj-muted", role: "status", "{MILESTONE_LOCKED_TEXT}" }
                }
                if !edit_denied && show_milestones {
                    MilestoneCreatePanel {
                        key: "mile-new-{project_id}-{roster_key}",
                        port: EditorPort(port.clone()),
                        project_id: project_id.clone(),
                        project_state: project_state.clone(),
                        owner_id: owner_id.clone(),
                        members: roster_ids.clone(),
                        members_ready: roster_ready,
                        milestones: page.as_ref().map(|found| found.items.clone()).unwrap_or_default(),
                        on_saved: reload_list,
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "proj-card", aria_label: "Milestone record",
                    h2 { class: "proj-h2", "Milestone {id}" }
                    match &picked_milestone {
                        Some(milestone) => rsx! {
                            div { key: "mile-{milestone.id}-v{milestone.version}-{milestone.state}",
                                {milestone_detail(milestone)}
                                if edit_denied {
                                    p { class: "proj-muted", role: "status", "{MILESTONE_LOCKED_TEXT}" }
                                }
                                if !edit_denied {
                                    MilestoneTransitionPanel {
                                        port: EditorPort(port.clone()),
                                        project_id: project_id.clone(),
                                        project_state: project_state.clone(),
                                        milestone: milestone.clone(),
                                        on_saved: reload_list,
                                    }
                                }
                                if !edit_denied {
                                    MilestoneRevisePanel {
                                        port: EditorPort(port.clone()),
                                        project_id: project_id.clone(),
                                        project_state: project_state.clone(),
                                        owner_id: owner_id.clone(),
                                        members: roster_ids.clone(),
                                        members_ready: roster_ready,
                                        milestone: milestone.clone(),
                                        milestones: page.as_ref().map(|found| found.items.clone()).unwrap_or_default(),
                                        on_saved: reload_list,
                                    }
                                }
                            }
                        },
                        None => not_found("Milestone not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectMembers(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
) -> Element {
    let mut picked = use_signal(|| None::<String>);
    let mut bound = use_signal(|| port.clone());
    let mut seen = use_signal(|| {
        format!(
            "{}\u{1f}{}\u{1f}{}",
            holding_slug,
            port.scope_stamp(),
            project_id
        )
    });
    let now = format!(
        "{}\u{1f}{}\u{1f}{}",
        holding_slug,
        port.scope_stamp(),
        project_id
    );
    if *seen.read() != now {
        seen.set(now);
        bound.set(port.clone());
        picked.set(None);
    } else if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want_project = project_id.clone();
    let list = use_resource(move || {
        let p = bound.read().clone();
        let want_project = want_project.clone();
        async move {
            if want_project.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_members(&want_project).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_record = project_id.clone();
    let record = use_resource(move || {
        let p = bound.read().clone();
        let want_record = want_record.clone();
        async move {
            if want_record.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project(&want_record).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let got = list.read();
    let (page, rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), member_rows(page), None),
        View::Fail(error) => (None, Vec::new(), Some(error.clone())),
        View::Wait => (None, Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let picked_member = page
        .as_ref()
        .zip(want.as_ref())
        .and_then(|(page, id)| find_member(page, id).cloned());
    let got_record = record.read();
    let record_ok = project_record_visible(&project_id, (*got_record).as_ref());
    let owner_id = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => Some(project.owner.clone()),
        _ => None,
    };
    let rows = if record_ok { rows } else { Vec::new() };
    let picked_member = if record_ok { picked_member } else { None };
    let want = if record_ok { want } else { None };
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Members", &holding_slug)}
            section { class: "proj-card", aria_label: "Project members",
                h2 { class: "proj-h2", "Members" }
                if waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && record_ok && list_error.is_none() && rows.is_empty() {
                    div { class: "proj-empty",
                        p { class: "proj-empty-title", "No members yet" }
                        p { class: "proj-muted", "Members will appear here as soon as they join the project." }
                    }
                }
                div { class: "proj-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "proj-row-title", "{row.title}" }
                                span { class: "proj-row-sub", "{row.sub}" }
                            }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "proj-card", aria_label: "Member record",
                    h2 { class: "proj-h2", "Member {id}" }
                    match &picked_member {
                        Some(member) => member_detail(member, owner_id.as_deref()),
                        None => not_found("Member not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WbsRecord(port: Arc<dyn ProjectsPort>, holding_slug: String, project_id: String) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want = project_id.clone();
    let record = use_resource(move || {
        let p = bound.read().clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_wbs(&want).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let got = record.read();
    let wbs_ok = wbs_visible(&project_id, (*got).as_ref());
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Work breakdown", &holding_slug)}
            section { class: "proj-card", aria_label: "Work breakdown record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(wbs)) => rsx! {
                        if wbs_ok {
                            {wbs_detail(wbs)}
                        }
                        if !wbs_ok {
                            {not_found("Work breakdown not found")}
                        }
                    },
                    View::Ready(None) => not_found("Work breakdown not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectGraphRecord(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
) -> Element {
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Project graph", &holding_slug)}
            GraphPanel {
                key: "graph-{holding_slug}-{project_id}-{port.scope_stamp()}",
                port: EditorPort(port.clone()),
                holding_slug: holding_slug.clone(),
                project_id: project_id.clone(),
            }
        }
    }
}

#[component]
fn GraphPanel(port: EditorPort, holding_slug: String, project_id: String) -> Element {
    Graph(port.0, holding_slug, project_id)
}

#[allow(non_snake_case)]
fn Graph(port: Arc<dyn ProjectsPort>, holding_slug: String, project_id: String) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want = project_id.clone();
    let record = use_resource(move || {
        let p = bound.read().clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project_graph(&want).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let got = record.read();
    let graph_ok = matches!((*got).as_ref(), Some(Ok(Some(graph))) if graph_scoped(graph, &project_id));
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        section { class: "proj-card", aria_label: "Project graph record",
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(Some(graph)) => rsx! {
                    if graph_ok {
                        {graph_detail(&holding_slug, graph)}
                    }
                    if !graph_ok {
                        {not_found("Project graph not found")}
                    }
                },
                View::Ready(None) => not_found("Project graph not found"),
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectActuals(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want = project_id.clone();
    let record = use_resource(move || {
        let p = bound.read().clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project(&want).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let got = record.read();
    let record_ok = project_record_visible(&project_id, (*got).as_ref());
    let project_state = match (*got).as_ref() {
        Some(Ok(Some(project))) if record_ok => Some(project.state.clone()),
        _ => None,
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let reload_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Actuals", &holding_slug)}
            section { class: "proj-card", aria_label: "Project actuals",
                h2 { class: "proj-h2", "Actuals" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(_project)) => rsx! {
                        if record_ok {
                        ActualsPanel {
                            key: "actuals-{holding_slug}-{project_id}-{port.scope_stamp()}",
                            port: EditorPort(port.clone()),
                            project_id: project_id.clone(),
                            project_state: project_state.clone(),
                            on_saved: reload_record,
                        }
                        }
                        if !record_ok {
                            {not_found("Project not found")}
                        }
                    },
                    View::Ready(None) => not_found("Project not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectHandoffs(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
) -> Element {
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Handoffs", &holding_slug)}
            HandoffsPanel {
                key: "handoffs-{holding_slug}-{project_id}-{port.scope_stamp()}",
                port: EditorPort(port.clone()),
                project_id: project_id.clone(),
            }
        }
    }
}

#[component]
fn HandoffsPanel(port: EditorPort, project_id: String) -> Element {
    Handoffs(port.0, project_id)
}

#[allow(non_snake_case)]
fn Handoffs(port: Arc<dyn ProjectsPort>, project_id: String) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want_list = project_id.clone();
    let list = use_resource(move || {
        let p = bound.read().clone();
        let want_list = want_list.clone();
        async move {
            if want_list.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_handoffs(&want_list).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_members = project_id.clone();
    let members = use_resource(move || {
        let p = bound.read().clone();
        let want_members = want_members.clone();
        async move {
            if want_members.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_members(&want_members).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_record = project_id.clone();
    let record = use_resource(move || {
        let p = bound.read().clone();
        let want_record = want_record.clone();
        async move {
            if want_record.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project(&want_record).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_access = project_id.clone();
    let access = use_resource(move || {
        let p = bound.read().clone();
        let want_access = want_access.clone();
        async move {
            if want_access.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.project_access(&want_access).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = list.read();
    let (page, rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), handoff_rows(page), None),
        View::Fail(error) => (None, Vec::new(), Some(error.clone())),
        View::Wait => (None, Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let picked_handoff = page
        .as_ref()
        .zip(want.as_ref())
        .and_then(|(page, id)| find_handoff(page, id).cloned());
    let reload_handoffs = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        let mut m = members;
        m.restart();
        let mut p = record;
        p.restart();
        let mut a = access;
        a.restart();
    });
    let got_access = access.read();
    let prepare_denied = !owner_write_visible((*got_access).as_ref());
    let got_members = members.read();
    let got_record = record.read();
    let record_ok = project_record_visible(&project_id, (*got_record).as_ref());
    let show_handoffs = handoffs_visible(&project_id, (*got_record).as_ref(), (*got).as_ref());
    let (roster_ids, roster_ready) = match (*got_members).as_ref() {
        Some(Ok(page)) => (
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };
    let roster_ready = roster_ready && record_ok;
    let roster_ids = if record_ok { roster_ids } else { Vec::new() };
    let roster_key = format!("{}-{}", roster_ready, roster_ids.join(","));
    let (owner_id, project_state, project_version) = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => (
            Some(project.owner.clone()),
            Some(project.state.clone()),
            project.version,
        ),
        _ => (None, None, 0),
    };
    let members_error = match (*got_members).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let record_error = match (*got_record).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let retry_members = Callback::new(move |_: ()| {
        let mut r = members;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let prepare_denied = prepare_denied
        || !record_ok
        || list_denied((*got_members).as_ref())
        || list_denied((*got_record).as_ref());
    let prepare_locked_visible = handoff_locked_visible(
        (*got_access).as_ref(),
        (*got_members).as_ref(),
        (*got_record).as_ref(),
    );
    let members_fail_visible = section_fail_visible((*got_members).as_ref());
    let record_fail_visible = section_fail_visible((*got_record).as_ref());
    let rows = if show_handoffs { rows } else { Vec::new() };
    let picked_handoff = if show_handoffs {
        picked_handoff
    } else {
        None
    };
    let want = if show_handoffs { want } else { None };
    rsx! {
        div {
            section { class: "proj-card", aria_label: "Project handoffs",
                h2 { class: "proj-h2", "Project handoffs" }
                if waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && show_handoffs && list_error.is_none() && rows.is_empty() {
                    div { class: "proj-empty",
                        p { class: "proj-empty-title", "No handoffs yet" }
                        p { class: "proj-muted", "Prepared handoffs will appear here as soon as they are sent." }
                    }
                }
                div { class: "proj-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "proj-row-title", "{row.title}" }
                                span { class: "proj-row-sub", "{row.sub}" }
                            }
                        }
                    }
                }
            }
            section { class: "proj-card", aria_label: "Prepare handoff",
                h2 { class: "proj-h2", "Prepare handoff" }
                if members_fail_visible {
                    if let Some(error) = &members_error {
                        {fail_block(error, retry_members)}
                    }
                }
                if record_fail_visible {
                    if let Some(error) = &record_error {
                        {fail_block(error, retry_record)}
                    }
                }
                if prepare_locked_visible {
                    p { class: "proj-muted", role: "status", "{HANDOFF_LOCKED_TEXT}" }
                }
                if !prepare_denied {
                HandoffPreparePanel {
                    key: "handoff-new-{project_id}-{roster_key}-v{project_version}-{project_state.clone().unwrap_or_default()}",
                    port: EditorPort(port.clone()),
                    project_id: project_id.clone(),
                    project_state: project_state.clone(),
                    project_version,
                    owner_id: owner_id.clone(),
                    members: roster_ids.clone(),
                    members_ready: roster_ready,
                    on_saved: reload_handoffs,
                }
                }
            }
            if let Some(id) = &want {
                section { class: "proj-card", aria_label: "Handoff record",
                    h2 { class: "proj-h2", "Handoff {id}" }
                    match &picked_handoff {
                        Some(handoff) => rsx! {
                            div { key: "handoff-{handoff.id}-v{handoff.version}-{handoff.status}-pv{project_version}",
                                {handoff_detail(handoff)}
                                HandoffDecidePanel {
                                    port: EditorPort(port.clone()),
                                    project_id: project_id.clone(),
                                    project_version,
                                    project_state: project_state.clone(),
                                    handoff: handoff.clone(),
                                    on_saved: reload_handoffs,
                                }
                            }
                        },
                        None => not_found("Handoff not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectTasks(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
) -> Element {
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Project tasks", &holding_slug)}
            TasksPanel {
                key: "tasks-{holding_slug}-{project_id}-{port.scope_stamp()}",
                port: EditorPort(port.clone()),
                project_id: project_id.clone(),
            }
        }
    }
}

#[component]
fn TasksPanel(port: EditorPort, project_id: String) -> Element {
    Tasks(port.0, project_id)
}

#[allow(non_snake_case)]
fn Tasks(port: Arc<dyn ProjectsPort>, project_id: String) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want_list = project_id.clone();
    let list = use_resource(move || {
        let p = bound.read().clone();
        let want_list = want_list.clone();
        async move {
            if want_list.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_project_tasks(&want_list).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_members = project_id.clone();
    let members = use_resource(move || {
        let p = bound.read().clone();
        let want_members = want_members.clone();
        async move {
            if want_members.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_members(&want_members).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_record = project_id.clone();
    let record = use_resource(move || {
        let p = bound.read().clone();
        let want_record = want_record.clone();
        async move {
            if want_record.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project(&want_record).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_workspace = project_id.clone();
    let workspace = use_resource(move || {
        let p = bound.read().clone();
        let want_workspace = want_workspace.clone();
        async move {
            if want_workspace.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project_task_creation_workspace(&want_workspace).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = list.read();
    let (page, rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), project_task_rows(page), None),
        View::Fail(error) => (None, Vec::new(), Some(error.clone())),
        View::Wait => (None, Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let picked_task = page
        .as_ref()
        .zip(want.as_ref())
        .and_then(|(page, id)| find_project_task(page, id).cloned());
    let reload_tasks = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        let mut m = members;
        m.restart();
        let mut p = record;
        p.restart();
        let mut w = workspace;
        w.restart();
    });
    let got_members = members.read();
    let got_record = record.read();
    let record_ok = project_record_visible(&project_id, (*got_record).as_ref());
    let (roster_ids, roster_ready) = match (*got_members).as_ref() {
        Some(Ok(page)) => (
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };
    let roster_ready = roster_ready && record_ok;
    let roster_ids = if record_ok { roster_ids } else { Vec::new() };
    let roster_key = format!("{}-{}", roster_ready, roster_ids.join(","));
    let (owner_id, project_state, project_version) = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => (
            Some(project.owner.clone()),
            Some(project.state.clone()),
            project.version,
        ),
        _ => (None, None, 0),
    };
    let members_error = match (*got_members).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let record_error = match (*got_record).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let retry_members = Callback::new(move |_: ()| {
        let mut r = members;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_workspace = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    let show_tasks = tasks_visible(&project_id, (*got_record).as_ref(), (*got).as_ref());
    let got_workspace = workspace.read();
    let create_allowed =
        task_create_allowed((*got_workspace).as_ref()) && record_ok;
    let denied_reason = task_create_denied_reason((*got_workspace).as_ref());
    let workspace_denied_visible = matches!(
        (*got_workspace).as_ref(),
        Some(Err(ProjectsError::Forbidden(_))) | Some(Err(ProjectsError::NotFound))
    );
    let workspace_error = match (*got_workspace).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let workspace_fail_visible = section_fail_visible((*got_workspace).as_ref());
    let members_fail_visible = section_fail_visible((*got_members).as_ref());
    let record_fail_visible = section_fail_visible((*got_record).as_ref());
    let rows = if show_tasks { rows } else { Vec::new() };
    let picked_task = if show_tasks {
        picked_task.filter(|task| task.project_id.as_deref() == Some(project_id.as_str()))
    } else {
        None
    };
    let want = if show_tasks { want } else { None };
    let assignees = match (*got_workspace).as_ref() {
        Some(Ok(found)) => project_assignee_options(
            &found.options,
            owner_id.as_deref(),
            &roster_ids,
            roster_ready,
        ),
        _ => Vec::new(),
    };
    let assignee_key = assignee_ids(&assignees).join(",");
    rsx! {
        div {
            section { class: "proj-card", aria_label: "Project tasks",
                h2 { class: "proj-h2", "Project tasks" }
                if waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && show_tasks && list_error.is_none() && rows.is_empty() {
                    div { class: "proj-empty",
                        p { class: "proj-empty-title", "No tasks yet" }
                        p { class: "proj-muted", "Tasks assigned to this project will appear here as soon as they are created." }
                    }
                }
                div { class: "proj-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "proj-row-title", "{row.title}" }
                                span { class: "proj-row-sub", "{row.sub}" }
                            }
                        }
                    }
                }
            }
            section { class: "proj-card", aria_label: "Create a task",
                h2 { class: "proj-h2", "Create a task" }
                if members_fail_visible {
                    if let Some(error) = &members_error {
                        {fail_block(error, retry_members)}
                    }
                }
                if record_fail_visible {
                    if let Some(error) = &record_error {
                        {fail_block(error, retry_record)}
                    }
                }
                if workspace_fail_visible {
                    if let Some(error) = &workspace_error {
                        {fail_block(error, retry_workspace)}
                    }
                }
                if let Some(reason) = &denied_reason {
                    p { class: "proj-muted", role: "status", "{reason}" }
                }
                if denied_reason.is_none() && workspace_denied_visible {
                    p { class: "proj-muted", role: "status", "{TASK_LOCKED_TEXT}" }
                }
                if create_allowed {
                ProjectTaskCreatePanel {
                    key: "task-new-{project_id}-{roster_key}-{assignee_key}-v{project_version}-{project_state.clone().unwrap_or_default()}",
                    port: EditorPort(port.clone()),
                    allowed: create_allowed,
                    denied_reason: denied_reason.clone(),
                    project_id: project_id.clone(),
                    project_state: project_state.clone(),
                    assignees: assignees.clone(),
                    initial_due_date: None,
                    on_saved: reload_tasks,
                }
                }
            }
            if let Some(id) = &want {
                section { class: "proj-card", aria_label: "Project task record",
                    h2 { class: "proj-h2", "Task {id}" }
                    match &picked_task {
                        Some(task) => rsx! {
                            TaskRecordPanel {
                                key: "task-{task.id}-v{task.version}-{task.state}",
                                port: EditorPort(port.clone()),
                                project_id: project_id.clone(),
                                task: task.clone(),
                                members: roster_ids.clone(),
                                members_ready: roster_ready,
                                on_saved: reload_tasks,
                            }
                        },
                        None => not_found("Task not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectTaskNew(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
    initial_due_date: Option<String>,
) -> Element {
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Create a Project task", &holding_slug)}
            TaskNewPanel {
                key: "task-new-{holding_slug}-{project_id}-{port.scope_stamp()}",
                port: EditorPort(port.clone()),
                holding_slug: holding_slug.clone(),
                project_id: project_id.clone(),
                initial_due_date: initial_due_date.clone(),
            }
        }
    }
}

#[component]
fn TaskNewPanel(
    port: EditorPort,
    holding_slug: String,
    project_id: String,
    initial_due_date: Option<String>,
) -> Element {
    TaskNew(port.0, holding_slug, project_id, initial_due_date)
}

#[allow(non_snake_case)]
fn TaskNew(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
    initial_due_date: Option<String>,
) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want_workspace = project_id.clone();
    let workspace = use_resource(move || {
        let p = bound.read().clone();
        let want_workspace = want_workspace.clone();
        async move {
            if want_workspace.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project_task_creation_workspace(&want_workspace).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_members = project_id.clone();
    let members = use_resource(move || {
        let p = bound.read().clone();
        let want_members = want_members.clone();
        async move {
            if want_members.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_members(&want_members).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let got_members = members.read();
    let got_workspace = workspace.read();
    let retry_workspace = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    let retry_members = Callback::new(move |_: ()| {
        let mut r = members;
        r.restart();
    });
    let reload_new = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
        let mut m = members;
        m.restart();
    });
    let workspace_visible = task_workspace_visible(&project_id, (*got_workspace).as_ref());
    let (roster_ids, roster_ready) = match (*got_members).as_ref() {
        Some(Ok(page)) => (
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };
    let roster_ready = roster_ready && workspace_visible;
    let roster_ids = if workspace_visible { roster_ids } else { Vec::new() };
    let roster_key = format!("{}-{}", roster_ready, roster_ids.join(","));
    let (project_state, project_version, project_title, project_owner) =
        match (*got_workspace).as_ref() {
            Some(Ok(found)) if workspace_visible => (
                Some(found.project.state.clone()),
                found.project.version,
                Some(found.project.title.clone()),
                Some(found.project.owner.clone()),
            ),
            _ => (None, 0, None, None),
        };
    let intro = match &project_title {
        Some(title) => {
            format!("Assign work within {title}. The task keeps this Project as its source.")
        }
        None => "Assign work within this Project. The task keeps this Project as its source."
            .to_owned(),
    };
    let members_error = match (*got_members).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let workspace_error = match (*got_workspace).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let create_allowed =
        task_create_allowed((*got_workspace).as_ref()) && workspace_visible;
    let denied_reason = task_create_denied_reason((*got_workspace).as_ref());
    let workspace_denied_visible = matches!(
        (*got_workspace).as_ref(),
        Some(Err(ProjectsError::Forbidden(_)))
    );
    let workspace_missing_visible =
        matches!((*got_workspace).as_ref(), Some(Err(ProjectsError::NotFound)));
    let members_fail_visible = section_fail_visible((*got_members).as_ref());
    let workspace_fail_visible = section_fail_visible((*got_workspace).as_ref());
    let waiting = (*got_workspace).is_none() || (*got_members).is_none();
    let record_like: Option<Result<Option<Project>, ProjectsError>> =
        match (*got_workspace).as_ref() {
            Some(Ok(found)) => Some(Ok(Some(found.project.clone()))),
            Some(Err(error)) => Some(Err(error.clone())),
            None => None,
        };
    let back_href = task_new_back_href(&holding_slug, &project_id, record_like.as_ref());
    let back_label = project_title
        .clone()
        .unwrap_or_else(|| "All projects".to_owned());
    let due_seed = task_new_due_seed(initial_due_date.as_deref());
    let assignees = match (*got_workspace).as_ref() {
        Some(Ok(found)) if workspace_visible => project_assignee_options(
            &found.options,
            project_owner.as_deref(),
            &roster_ids,
            roster_ready,
        ),
        _ => Vec::new(),
    };
    let assignee_key = assignee_ids(&assignees).join(",");
    rsx! {
        section { class: "proj-card", aria_label: "Create a Project task",
            if let Some(href) = &back_href {
                a { class: "proj-muted", href: "{href}", "← {back_label}" }
            }
            p { class: "proj-muted", "{intro}" }
            if waiting {
                p { class: "proj-muted", "Loading…" }
            }
            if workspace_missing_visible {
                {record_unavailable()}
            }
            if workspace_fail_visible {
                if let Some(error) = &workspace_error {
                    {fail_block(error, retry_workspace)}
                }
            }
            if members_fail_visible {
                if let Some(error) = &members_error {
                    {fail_block(error, retry_members)}
                }
            }
            if let Some(reason) = &denied_reason {
                p { class: "proj-muted", role: "status", "{reason}" }
            }
            if denied_reason.is_none() && workspace_denied_visible {
                p { class: "proj-muted", role: "status", "{TASK_LOCKED_TEXT}" }
            }
            if create_allowed {
                ProjectTaskCreatePanel {
                    key: "task-new-page-{project_id}-{roster_key}-{assignee_key}-v{project_version}-{project_state.clone().unwrap_or_default()}-{due_seed}",
                    port: EditorPort(port.clone()),
                    allowed: create_allowed,
                    denied_reason: denied_reason.clone(),
                    project_id: project_id.clone(),
                    project_state: project_state.clone(),
                    assignees: assignees.clone(),
                    initial_due_date: Some(due_seed.clone()),
                    on_saved: reload_new,
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectStructure(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
) -> Element {
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Work breakdown", &holding_slug)}
            StructurePanel {
                key: "structure-{holding_slug}-{project_id}-{port.scope_stamp()}",
                port: EditorPort(port.clone()),
                project_id: project_id.clone(),
            }
        }
    }
}

#[component]
fn PackageClosurePanel(
    port: EditorPort,
    project_id: String,
    project_state: Option<String>,
    milestone: Milestone,
    milestones: Vec<Milestone>,
    open_tasks: Vec<Row>,
    tasks_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    PackageClosure(
        port.0,
        project_id,
        project_state,
        milestone,
        milestones,
        open_tasks,
        tasks_ready,
        on_saved,
    )
}

#[allow(non_snake_case)]
fn PackageClosure(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    project_state: Option<String>,
    milestone: Milestone,
    milestones: Vec<Milestone>,
    open_tasks: Vec<Row>,
    tasks_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<TransitionMilestone>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let prior_milestone = milestone.clone();
    let submit: Resource<Result<Option<(TransitionReceipt, Option<String>)>, ProjectsError>> =
        use_resource(move || {
            let p = submit_port.clone();
            let prior = prior_milestone.clone();
            async move {
                match intent.read().clone() {
                    Some(draft) => {
                        let outcome = match p.transition_milestone(&draft).await {
                            Ok(receipt) => Ok(Some(receipt)),
                            Err(error) => {
                                milestone_transition_resumed_outcome(&p, &draft, &prior, error)
                                    .await
                            }
                        };
                        let receipt = match outcome? {
                            Some(receipt) => receipt,
                            None => return Ok(None),
                        };
                        let readback = match p.get_wbs(&draft.project_id).await {
                            Ok(Some(wbs)) => {
                                let line = closure_wbs_readback_line(&receipt, &wbs);
                                match (line, p.list_milestones(&draft.project_id).await) {
                                    (Some(line), Ok(page)) => {
                                        match closure_dependency_reload_line(
                                            &receipt, &page, &wbs,
                                        ) {
                                            Some(reload) => Some(format!("{line} {reload}")),
                                            None => Some(line),
                                        }
                                    }
                                    (line, _) => line,
                                }
                            }
                            _ => None,
                        };
                        Ok(Some((receipt, readback)))
                    }
                    None => Ok(None),
                }
            }
        });
    let got_submit = submit.read();
    let (receipt, readback, submit_error) = match ((*got_submit).as_ref(), intent.read().clone())
    {
        (Some(Ok(Some((done, latest)))), Some(_)) => (Some(done.clone()), latest.clone(), None),
        (Some(Err(error)), Some(_)) => (None, None, Some(error.clone())),
        _ => (None, None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let milestone_state = milestone.state.clone();
    let milestone_version = milestone.version;
    let frozen = project_state.as_deref().is_some_and(project_frozen);
    let already_closed = matches!(milestone_state.as_str(), "completed" | "cancelled");
    let open_children = open_child_packages(&milestones, &milestone.id);
    let child_titles = open_children
        .iter()
        .map(|row| row.title.clone())
        .collect::<Vec<String>>()
        .join(", ");
    let task_titles = open_tasks
        .iter()
        .map(|row| row.title.clone())
        .collect::<Vec<String>>()
        .join(", ");
    let fields_blocked = submitting
        || held
        || receipt.is_some()
        || frozen
        || !tasks_ready
        || already_closed
        || !open_children.is_empty()
        || !open_tasks.is_empty();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let draft_project = project_id.clone();
    let draft_milestone = milestone.clone();
    let draft_milestones = milestones.clone();
    let draft_tasks = open_tasks.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Close work package",
            h3 { class: "proj-h3", "Close work package" }
            p { class: "proj-muted", "Only the project owner may close this work package. Close child work packages and assigned tasks first; the server re-checks owner, version, children and tasks." }
            if !tasks_ready {
                p { class: "proj-muted", role: "status", "Closing is available once the project tasks have loaded." }
            }
            if frozen {
                p { class: "proj-muted", role: "status", "This project is not active. Reopen it before closing work packages." }
            }
            if already_closed {
                p { class: "proj-muted", role: "status", "This work package is already {milestone_state}." }
            }
            if !open_children.is_empty() {
                p { class: "proj-muted", role: "status", "Complete or cancel the child work packages first: {child_titles}" }
            }
            if !open_tasks.is_empty() {
                p { class: "proj-muted", role: "status", "Complete or cancel the assigned tasks first: {task_titles}" }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Work package closed" }
                    p { class: "proj-muted", "Package {done.id} is now {done.state} (version {done.version}). Reload to review the work breakdown." }
                    if let Some(line) = &readback {
                        p { class: "proj-muted", role: "status", "{line}" }
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload work breakdown"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {write_fail_block(error, retry_same, reload)}
                button {
                    class: "proj-btn proj-btn-ghost",
                    type: "button",
                    onclick: move |_| reload.call(()),
                    "Reload work breakdown"
                }
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "structure-close-reason-{milestone.id}", "Reason" }
                textarea {
                    id: "structure-close-reason-{milestone.id}",
                    class: "proj-input",
                    value: "{reason_now}",
                    disabled: fields_blocked,
                    oninput: move |event| reason.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: fields_blocked,
                    onclick: move |_| {
                        if intent.read().is_some() {
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        match transition_nonce() {
                            Some(nonce) => {
                                let key = transition_key(&nonce, milestone_version);
                                match closure_draft(
                                    &draft_project,
                                    &draft_milestone,
                                    &draft_milestones,
                                    &draft_tasks,
                                    &reason.read().clone(),
                                    &key,
                                ) {
                                    Ok(draft) => {
                                        validation.set(None);
                                        intent.set(Some(draft));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => {
                                        validation.set(Some(message));
                                    }
                                }
                            }
                            None => {
                                validation.set(Some("Refresh the page and try again.".to_owned()));
                            }
                        }
                    },
                    if submitting { "Closing…" } else { "Close work package" }
                }
            }
        }
    }
}

#[component]
fn StructurePanel(port: EditorPort, project_id: String) -> Element {
    Structure(port.0, project_id)
}

#[allow(non_snake_case)]
fn Structure(port: Arc<dyn ProjectsPort>, project_id: String) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want_list = project_id.clone();
    let list = use_resource(move || {
        let p = bound.read().clone();
        let want_list = want_list.clone();
        async move {
            if want_list.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_milestones(&want_list).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_record = project_id.clone();
    let record = use_resource(move || {
        let p = bound.read().clone();
        let want_record = want_record.clone();
        async move {
            if want_record.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project(&want_record).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_logs = project_id.clone();
    let logs = use_resource(move || {
        let p = bound.read().clone();
        let want_logs = want_logs.clone();
        async move {
            if want_logs.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_work_logs(&want_logs).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_costs = project_id.clone();
    let costs = use_resource(move || {
        let p = bound.read().clone();
        let want_costs = want_costs.clone();
        async move {
            if want_costs.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_cost_allocations(&want_costs).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_access = project_id.clone();
    let access = use_resource(move || {
        let p = bound.read().clone();
        let want_access = want_access.clone();
        async move {
            if want_access.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.project_access(&want_access).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_graph = project_id.clone();
    let graph = use_resource(move || {
        let p = bound.read().clone();
        let want_graph = want_graph.clone();
        async move {
            if want_graph.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project_graph(&want_graph).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_wbs = project_id.clone();
    let wbs = use_resource(move || {
        let p = bound.read().clone();
        let want_wbs = want_wbs.clone();
        async move {
            if want_wbs.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_wbs(&want_wbs).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_workspace = project_id.clone();
    let workspace = use_resource(move || {
        let p = bound.read().clone();
        let want_workspace = want_workspace.clone();
        async move {
            if want_workspace.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project_task_creation_workspace(&want_workspace).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_members = project_id.clone();
    let members = use_resource(move || {
        let p = bound.read().clone();
        let want_members = want_members.clone();
        async move {
            if want_members.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_members(&want_members).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = list.read();
    let (page, rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), milestone_rows(page), None),
        View::Fail(error) => (None, Vec::new(), Some(error.clone())),
        View::Wait => (None, Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let picked_milestone = page
        .as_ref()
        .zip(want.as_ref())
        .and_then(|(page, id)| find_milestone(page, id).cloned());
    let reload_structure = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        let mut p = record;
        p.restart();
        let mut w = logs;
        w.restart();
        let mut c = costs;
        c.restart();
        let mut a = access;
        a.restart();
        let mut g = graph;
        g.restart();
        let mut b = wbs;
        b.restart();
        let mut w = workspace;
        w.restart();
        let mut m = members;
        m.restart();
    });
    let got_access = access.read();
    let structure_denied =
        !owner_write_visible((*got_access).as_ref()) || revoked_access((*got_access).as_ref());
    let owner_proof = access_owner((*got_access).as_ref());
    let got_record = record.read();
    let record_ok = project_record_visible(&project_id, (*got_record).as_ref());
    let show_milestones = milestones_visible(&project_id, (*got_record).as_ref(), (*got).as_ref());
    let structure_denied =
        structure_denied || !record_ok || list_denied((*got_record).as_ref());
    let (project_state, project_version) = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => (Some(project.state.clone()), project.version),
        _ => (None, 0),
    };
    let record_error = match (*got_record).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let got_logs = logs.read();
    let got_costs = costs.read();
    let logs_error = match (*got_logs).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let costs_error = match (*got_costs).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let retry_logs = Callback::new(move |_: ()| {
        let mut r = logs;
        r.restart();
    });
    let retry_costs = Callback::new(move |_: ()| {
        let mut r = costs;
        r.restart();
    });
    let (sources, sources_ready) = match ((*got_logs).as_ref(), (*got_costs).as_ref()) {
        (Some(Ok(log_page)), Some(Ok(cost_page))) => (actual_options(log_page, cost_page), true),
        _ => (Vec::new(), false),
    };
    let sources_scoped = matches!((*got_logs).as_ref(), Some(Ok(page)) if page.items.iter().all(|log| log.project_id == project_id))
        && matches!((*got_costs).as_ref(), Some(Ok(page)) if page.items.iter().all(|alloc| alloc.project_id == project_id));
    let sources_ready = sources_ready && sources_scoped;
    let sources = if sources_scoped { sources } else { Vec::new() };
    let sources_key = format!(
        "{}-{}",
        sources_ready,
        sources
            .iter()
            .map(|option| format!("{}:{}:{}", option.kind, option.id, option.version))
            .collect::<Vec<String>>()
            .join(",")
    );
    let link_sources = linkable_actual_options(&sources, owner_proof);
    let link_visible = link_panel_visible(owner_proof, link_sources.len(), sources_ready)
        && !revoked_access((*got_access).as_ref());
    let structure_locked_visible =
        owner_locked_visible((*got_access).as_ref(), (*got_record).as_ref());
    let logs_fail_visible = section_fail_visible((*got_logs).as_ref());
    let costs_fail_visible = section_fail_visible((*got_costs).as_ref());
    let record_fail_visible = section_fail_visible((*got_record).as_ref());
    let rows = if show_milestones { rows } else { Vec::new() };
    let picked_milestone = if show_milestones {
        picked_milestone
    } else {
        None
    };
    let want = if show_milestones { want } else { None };
    let got_graph = graph.read();
    let graph_ok = matches!((*got_graph).as_ref(), Some(Ok(Some(found))) if graph_scoped(found, &project_id));
    let graph_owned = match (*got_graph).as_ref() {
        Some(Ok(Some(found))) if graph_ok => Some(found.clone()),
        _ => None,
    };
    let picked_id = picked_milestone.as_ref().map(|found| found.id.clone());
    let assign_opts = match (&graph_owned, &picked_id) {
        (Some(found), Some(id)) => assign_options(found, id),
        _ => Vec::new(),
    };
    let unassign_opts = match (&graph_owned, &picked_id) {
        (Some(found), Some(id)) => unassign_options(found, id),
        _ => Vec::new(),
    };
    let tasks_ready = graph_owned.is_some();
    let graph_error = match (*got_graph).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let retry_graph = Callback::new(move |_: ()| {
        let mut r = graph;
        r.restart();
    });
    let graph_fail_visible = section_fail_visible((*got_graph).as_ref());
    let tasks_key = format!(
        "{}-{}-{}",
        tasks_ready,
        assign_opts
            .iter()
            .map(|option| format!(
                "{}:{}:{}:{}",
                option.id, option.version, option.binding_version, option.state
            ))
            .collect::<Vec<String>>()
            .join(","),
        unassign_opts
            .iter()
            .map(|option| format!(
                "{}:{}:{}:{}",
                option.id, option.version, option.binding_version, option.state
            ))
            .collect::<Vec<String>>()
            .join(",")
    );
    let got_wbs = wbs.read();
    let wbs_ok = wbs_visible(&project_id, (*got_wbs).as_ref());
    let got_members = members.read();
    let (roster_ids, roster_ready) = match (*got_members).as_ref() {
        Some(Ok(page)) => (
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };
    let roster_ready = roster_ready && record_ok;
    let roster_ids = if record_ok { roster_ids } else { Vec::new() };
    let roster_key = format!("{}-{}", roster_ready, roster_ids.join(","));
    let owner_id = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if record_ok => Some(project.owner.clone()),
        _ => None,
    };
    let milestone_create_denied = project_edit_denied(
        access_write((*got_access).as_ref()),
        (*got_members).as_ref(),
        (*got_record).as_ref(),
    ) || revoked_access((*got_access).as_ref());
    let members_error = match (*got_members).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let retry_members = Callback::new(move |_: ()| {
        let mut m = members;
        m.restart();
    });
    let members_fail_visible = section_fail_visible((*got_members).as_ref());
    let got_child_workspace = workspace.read();
    let child_create_allowed =
        task_create_allowed((*got_child_workspace).as_ref()) && record_ok;
    let child_denied_reason = task_create_denied_reason((*got_child_workspace).as_ref());
    let child_assignees_ready =
        task_workspace_visible(&project_id, (*got_child_workspace).as_ref()) && roster_ready;
    let child_assignees = match (*got_child_workspace).as_ref() {
        Some(Ok(found)) => project_assignee_options(
            &found.options,
            owner_id.as_deref(),
            &roster_ids,
            roster_ready,
        ),
        _ => Vec::new(),
    };
    let child_key = format!(
        "{}-{}-{}-{}",
        child_create_allowed,
        child_assignees_ready,
        roster_key,
        assignee_ids(&child_assignees).join(",")
    );
    let closure_milestones = if show_milestones {
        page.as_ref()
            .map(|found| found.items.clone())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let closure_children = match &picked_milestone {
        Some(milestone) => open_child_packages(&closure_milestones, &milestone.id),
        None => Vec::new(),
    };
    let closure_tasks = match (&graph_owned, &picked_id) {
        (Some(found), Some(id)) => open_package_tasks(found, id),
        _ => Vec::new(),
    };
    let closure_key = format!(
        "{}-{}-{}",
        wbs_ok,
        closure_children
            .iter()
            .map(|row| format!("{}:{}", row.id, row.sub))
            .collect::<Vec<String>>()
            .join(","),
        closure_tasks
            .iter()
            .map(|row| format!("{}:{}", row.id, row.sub))
            .collect::<Vec<String>>()
            .join(",")
    );
    rsx! {
        div {
            section { class: "proj-card", aria_label: "Work packages",
                h2 { class: "proj-h2", "Work packages" }
                if waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && show_milestones && list_error.is_none() && rows.is_empty() {
                    div { class: "proj-empty",
                        p { class: "proj-empty-title", "No work packages yet" }
                        p { class: "proj-muted", "Milestones will appear here as soon as they are added to the project." }
                    }
                }
                div { class: "proj-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "proj-row-title", "{row.title}" }
                                span { class: "proj-row-sub", "{row.sub}" }
                            }
                        }
                    }
                }
            }
            section { class: "proj-card", aria_label: "Add milestone",
                h2 { class: "proj-h2", "Add milestone" }
                if members_fail_visible {
                    if let Some(error) = &members_error {
                        {fail_block(error, retry_members)}
                    }
                }
                if milestone_create_denied {
                    p { class: "proj-muted", role: "status", "{MILESTONE_LOCKED_TEXT}" }
                }
                if !milestone_create_denied && show_milestones {
                    MilestoneCreatePanel {
                        key: "mile-new-{project_id}-{roster_key}",
                        port: EditorPort(port.clone()),
                        project_id: project_id.clone(),
                        project_state: project_state.clone(),
                        owner_id: owner_id.clone(),
                        members: roster_ids.clone(),
                        members_ready: roster_ready,
                        milestones: closure_milestones.clone(),
                        on_saved: reload_structure,
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "proj-card", aria_label: "Work package {id}",
                    h2 { class: "proj-h2", "Work package {id}" }
                    match &picked_milestone {
                        Some(milestone) => rsx! {
                            div { key: "structure-{milestone.id}-v{milestone.version}-pv{project_version}",
                                {milestone_detail(milestone)}
                                if !blocked_predecessor_rows(milestone, &closure_milestones).is_empty() {
                                    p { class: "proj-muted", role: "status", "Blocked until complete:" }
                                    div { class: "proj-rows",
                                        for predecessor in blocked_predecessor_rows(milestone, &closure_milestones) {
                                            button {
                                                key: "blocked-{predecessor.id}",
                                                class: "proj-row",
                                                onclick: move |_| picked.set(Some(predecessor.id.clone())),
                                                span {
                                                    span { class: "proj-row-title", "{predecessor.title}" }
                                                    span { class: "proj-row-sub", "Open predecessor · {predecessor.sub}" }
                                                }
                                            }
                                        }
                                    }
                                }
                                if record_fail_visible {
                                    if let Some(error) = &record_error {
                                        {fail_block(error, retry_record)}
                                    }
                                }
                                if logs_fail_visible {
                                    if let Some(error) = &logs_error {
                                        {fail_block(error, retry_logs)}
                                    }
                                }
                                if costs_fail_visible {
                                    if let Some(error) = &costs_error {
                                        {fail_block(error, retry_costs)}
                                    }
                                }
                                if graph_fail_visible {
                                    if let Some(error) = &graph_error {
                                        {fail_block(error, retry_graph)}
                                    }
                                }
                                if structure_locked_visible {
                                    p { class: "proj-muted", role: "status", "{STRUCTURE_LOCKED_TEXT}" }
                                }
                                if !structure_denied {
                                TaskAssignPanel {
                                    key: "structure-assign-{milestone.id}-v{milestone.version}-pv{project_version}-{project_state.clone().unwrap_or_default()}-{tasks_key}",
                                    port: EditorPort(port.clone()),
                                    project_id: project_id.clone(),
                                    project_state: project_state.clone(),
                                    project_version,
                                    milestone: milestone.clone(),
                                    tasks: assign_opts.clone(),
                                    tasks_ready,
                                    on_saved: reload_structure,
                                }
                                }
                                if !structure_denied {
                                TaskCreateUnderPanel {
                                    key: "structure-child-{milestone.id}-v{milestone.version}-pv{project_version}-{project_state.clone().unwrap_or_default()}-{child_key}",
                                    port: EditorPort(port.clone()),
                                    allowed: child_create_allowed,
                                    denied_reason: child_denied_reason.clone(),
                                    project_id: project_id.clone(),
                                    project_state: project_state.clone(),
                                    project_version,
                                    milestone: milestone.clone(),
                                    assignees: child_assignees.clone(),
                                    assignees_ready: child_assignees_ready,
                                    on_saved: reload_structure,
                                }
                                }
                                if !structure_denied {
                                TaskUnassignPanel {
                                    key: "structure-unassign-{milestone.id}-v{milestone.version}-pv{project_version}-{project_state.clone().unwrap_or_default()}-{tasks_key}",
                                    port: EditorPort(port.clone()),
                                    project_id: project_id.clone(),
                                    project_state: project_state.clone(),
                                    project_version,
                                    milestone: milestone.clone(),
                                    tasks: unassign_opts.clone(),
                                    tasks_ready,
                                    on_saved: reload_structure,
                                }
                                }
                                if !structure_denied {
                                PackageClosurePanel {
                                    key: "structure-close-{milestone.id}-v{milestone.version}-pv{project_version}-{project_state.clone().unwrap_or_default()}-{closure_key}",
                                    port: EditorPort(port.clone()),
                                    project_id: project_id.clone(),
                                    project_state: project_state.clone(),
                                    milestone: milestone.clone(),
                                    milestones: closure_milestones.clone(),
                                    open_tasks: closure_tasks.clone(),
                                    tasks_ready,
                                    on_saved: reload_structure,
                                }
                                }
                                if link_visible {
                                LinkActualPanel {
                                    key: "structure-link-{milestone.id}-v{milestone.version}-pv{project_version}-{project_state.clone().unwrap_or_default()}-{sources_key}-own{owner_proof != Some(false)}-{link_sources.len()}",
                                    port: EditorPort(port.clone()),
                                    project_id: project_id.clone(),
                                    project_state: project_state.clone(),
                                    project_version,
                                    milestone: milestone.clone(),
                                    sources: link_sources.clone(),
                                    sources_ready,
                                    on_saved: reload_structure,
                                }
                                }
                            }
                        },
                        None => not_found("Work package not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectAttachments(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
) -> Element {
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Attachments", &holding_slug)}
            AttachmentsPanel {
                key: "attachments-{holding_slug}-{project_id}-{port.scope_stamp()}",
                port: EditorPort(port.clone()),
                holding_slug: holding_slug.clone(),
                project_id: project_id.clone(),
            }
        }
    }
}

#[component]
fn AttachmentsPanel(port: EditorPort, holding_slug: String, project_id: String) -> Element {
    Attachments(port.0, holding_slug, project_id)
}

#[allow(non_snake_case)]
fn Attachments(port: Arc<dyn ProjectsPort>, holding_slug: String, project_id: String) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let want_list = project_id.clone();
    let list = use_resource(move || {
        let p = bound.read().clone();
        let want_list = want_list.clone();
        async move {
            if want_list.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.list_attachment_sets(&want_list).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_record = project_id.clone();
    let record = use_resource(move || {
        let p = bound.read().clone();
        let want_record = want_record.clone();
        async move {
            if want_record.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.get_project(&want_record).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let want_access = project_id.clone();
    let access = use_resource(move || {
        let p = bound.read().clone();
        let want_access = want_access.clone();
        async move {
            if want_access.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                let stamp = p.scope_stamp();
                let outcome = p.project_access(&want_access).await;
                stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = list.read();
    let (page, rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), attachment_set_rows(page), None),
        View::Fail(error) => (None, Vec::new(), Some(error.clone())),
        View::Wait => (None, Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let record_ok = project_record_visible(&project_id, (*got_record).as_ref());
    let project_now = match (*got_record).as_ref() {
        Some(Ok(Some(project))) if project.id == project_id => Some(project.clone()),
        _ => None,
    };
    let record_error = match (*got_record).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let picked_set = page
        .as_ref()
        .zip(want.as_ref())
        .and_then(|(page, id)| find_attachment_set(page, id).cloned());
    let picked_set = picked_set
        .filter(|set| set.target_type == "project" && set.target_id == project_id);
    let sets_scoped =
        attachments_visible(&project_id, (*got_record).as_ref(), (*got).as_ref());
    let rows = if sets_scoped { rows } else { Vec::new() };
    let want = if sets_scoped { want } else { None };
    let reload_sets = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        let mut p = record;
        p.restart();
        let mut a = access;
        a.restart();
    });
    let got_access = access.read();
    let documents_denied = !record_ok
        || !owner_write_visible((*got_access).as_ref())
        || list_denied((*got_record).as_ref());
    let documents_locked_visible =
        owner_locked_visible((*got_access).as_ref(), (*got_record).as_ref());
    let record_fail_visible = section_fail_visible((*got_record).as_ref());
    let supersedes_now = match (&page, &picked_set) {
        (Some(found), Some(set)) => supersede_options(found, set),
        _ => Vec::new(),
    };
    let supersede_key = supersedes_now
        .iter()
        .map(|option| option.link.id.clone())
        .collect::<Vec<String>>()
        .join(",");
    rsx! {
        div {
            section { class: "proj-card", aria_label: "Project attachments",
                h2 { class: "proj-h2", "Project attachments" }
                if waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && sets_scoped && list_error.is_none() && rows.is_empty() {
                    div { class: "proj-empty",
                        p { class: "proj-empty-title", "No file sets yet" }
                        p { class: "proj-muted", "Staged file sets for this project will appear here." }
                    }
                }
                div { class: "proj-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "proj-row-title", "{row.title}" }
                                span { class: "proj-row-sub", "{row.sub}" }
                            }
                        }
                    }
                }
                if record_fail_visible {
                    if let Some(error) = &record_error {
                        {fail_block(error, retry_record)}
                    }
                }
                if documents_locked_visible {
                    p { class: "proj-muted", role: "status", "{DOCUMENT_LOCKED_TEXT}" }
                }
                if let Some(project) = &project_now {
                    if !documents_denied {
                    AttachmentSetCreatePanel {
                        key: "attach-create-{project.id}-v{project.version}",
                        port: EditorPort(port.clone()),
                        project: project.clone(),
                        on_saved: reload_sets,
                    }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "proj-card", aria_label: "Attachment set",
                    h2 { class: "proj-h2", "Attachment set {id}" }
                    match &picked_set {
                        Some(set) => rsx! {
                            div { key: "attach-{set.id}-v{set.expected_target_version}-{set.state}",
                                {attachment_set_detail(set)}
                                div { class: "proj-rows",
                                    for link in set.links.clone() {
                                        AttachmentOpenPanel {
                                            key: "attach-open-{set.id}-{project_id}-{link.id}-{link.link_state}-{link.source_state.as_deref().unwrap_or_default()}-{port.scope_stamp()}",
                                            port: EditorPort(port.clone()),
                                            holding_slug: holding_slug.clone(),
                                            project_id: project_id.clone(),
                                            set_id: set.id.clone(),
                                            link: link.clone(),
                                        }
                                    }
                                }
                                if documents_locked_visible {
                                    p { class: "proj-muted", role: "status", "{DOCUMENT_LOCKED_TEXT}" }
                                }
                                if !documents_denied {
                                AttachmentStagePanel {
                                    key: "attach-stage-{set.id}-v{set.expected_target_version}-{set.state}-{set.links.len()}-{supersede_key}",
                                    port: EditorPort(port.clone()),
                                    set: set.clone(),
                                    project: project_now.clone(),
                                    supersedes: supersedes_now.clone(),
                                    on_saved: reload_sets,
                                }
                                }
                                if !documents_denied {
                                AttachmentBindPanel {
                                    port: EditorPort(port.clone()),
                                    set: set.clone(),
                                    project: project_now.clone(),
                                    on_saved: reload_sets,
                                }
                                }
                            }
                        },
                        None => not_found("Attachment set not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectWorkers(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    person_id: String,
) -> Element {
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Project workers", &holding_slug)}
            WorkersPanel {
                key: "workers-{holding_slug}-{person_id}-{port.scope_stamp()}",
                port: EditorPort(port.clone()),
                person_id: person_id.clone(),
            }
        }
    }
}

#[component]
fn WorkersPanel(port: EditorPort, person_id: String) -> Element {
    Workers(port.0, person_id)
}

#[allow(non_snake_case)]
fn Workers(port: Arc<dyn ProjectsPort>, person_id: String) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let mut account_pick = use_signal(|| None::<String>);
    let mut person_pick = use_signal(|| {
        if person_id.is_empty() {
            None
        } else {
            Some(person_id.clone())
        }
    });
    let mut account_query = use_signal(String::new);
    let mut people_query = use_signal(String::new);
    let mut account_intent = use_signal(|| None::<String>);
    let mut people_intent = use_signal(|| None::<String>);
    let record = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let selection = WorkerSelection {
                account_id: account_pick.read().clone(),
                person_id: person_pick.read().clone(),
            };
            let outcome = p.get_worker_startup(&selection).await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let accounts = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            match account_intent.read().clone() {
                Some(query) => {
                    let outcome = p.list_worker_accounts(&query).await.map(Some);
                    stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                }
                None => Ok(None),
            }
        }
    });
    let people = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            match people_intent.read().clone() {
                Some(query) => {
                    let outcome = p.list_worker_people(&query).await.map(Some);
                    stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
                }
                None => Ok(None),
            }
        }
    });
    let got = record.read();
    let got_accounts = accounts.read();
    let got_people = people.read();
    let want_account = account_pick.read().clone();
    let want_person = person_pick.read().clone();
    let mismatch = match (*got).as_ref() {
        Some(Ok(current)) => {
            !worker_view_matches(current, want_account.as_deref(), want_person.as_deref())
        }
        _ => false,
    };
    let mismatch_error = worker_mismatch_error();
    let denied = worker_denied((*got).as_ref());
    let searches_visible = !mismatch && worker_searches_visible((*got).as_ref());
    let view_ready = match (*got).as_ref() {
        Some(Ok(view)) if !mismatch => Some(view.clone()),
        _ => None,
    };
    let actions = view_ready.as_ref().map(worker_actions).unwrap_or_default();
    let retry_view = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let reload_view = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts;
        r.restart();
    });
    let retry_people = Callback::new(move |_: ()| {
        let mut r = people;
        r.restart();
    });
    let account_query_now = account_query.read().clone();
    let people_query_now = people_query.read().clone();
    rsx! {
        div {
            section { class: "proj-card", aria_label: "Worker preparation",
                h2 { class: "proj-h2", "Prepare a Project worker" }
                p { class: "proj-muted", "Use an existing Company account and a real employee profile. Placement is HR-only; it grants no system access, compensation, pay group or leave entitlement. Ordinary Project roles cannot edit personnel records; the server refuses without HR authority." }
                if denied {
                    p { class: "proj-muted", role: "status", "{WORKER_LOCKED_TEXT}" }
                }
                if searches_visible {
                h3 { class: "proj-h3", "Company accounts" }
                div { class: "proj-form",
                    label { class: "proj-label", r#for: "worker-account-query", "Search Company accounts" }
                    input {
                        id: "worker-account-query",
                        class: "proj-input",
                        value: "{account_query_now}",
                        oninput: move |event| account_query.set(event.value()),
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            account_intent.set(Some(account_query.read().clone()));
                            let mut r = accounts;
                            r.restart();
                        },
                        "Search eligible accounts"
                    }
                }
                match view((*got_accounts).as_ref()) {
                    View::Wait => rsx! { p { class: "proj-muted", "Search to list eligible accounts." } },
                    View::Fail(error) => fail_block(error, retry_accounts),
                    View::Ready(None) => rsx! { p { class: "proj-muted", "Search to list eligible accounts." } },
                    View::Ready(Some(page)) => rsx! {
                        if page.items.is_empty() {
                            div { class: "proj-empty",
                                p { class: "proj-empty-title", "No eligible accounts" }
                                p { class: "proj-muted", "No Company account matches this search." }
                            }
                        }
                        div { class: "proj-rows",
                            for row in worker_account_rows(page) {
                                button {
                                    key: "{row.id}",
                                    class: if want_account.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                    aria_pressed: if want_account.as_ref() == Some(&row.id) { "true" } else { "false" },
                                    onclick: move |_| {
                                        person_pick.set(None);
                                        account_pick.set(Some(row.id.clone()));
                                        let mut r = record;
                                        r.restart();
                                    },
                                    span {
                                        span { class: "proj-row-title", "{row.title}" }
                                        span { class: "proj-row-sub", "{row.sub}" }
                                    }
                                }
                            }
                        }
                    },
                }
                h3 { class: "proj-h3", "Employee profiles" }
                div { class: "proj-form",
                    label { class: "proj-label", r#for: "worker-people-query", "Search employee profiles" }
                    input {
                        id: "worker-people-query",
                        class: "proj-input",
                        value: "{people_query_now}",
                        oninput: move |event| people_query.set(event.value()),
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            people_intent.set(Some(people_query.read().clone()));
                            let mut r = people;
                            r.restart();
                        },
                        "Search eligible employee profiles"
                    }
                }
                match view((*got_people).as_ref()) {
                    View::Wait => rsx! { p { class: "proj-muted", "Search to list eligible employee profiles." } },
                    View::Fail(error) => fail_block(error, retry_people),
                    View::Ready(None) => rsx! { p { class: "proj-muted", "Search to list eligible employee profiles." } },
                    View::Ready(Some(page)) => rsx! {
                        if page.items.is_empty() {
                            div { class: "proj-empty",
                                p { class: "proj-empty-title", "No eligible employee profiles" }
                                p { class: "proj-muted", "No employee profile matches this search." }
                            }
                        }
                        div { class: "proj-rows",
                            for row in worker_person_rows(page) {
                                button {
                                    key: "{row.id}",
                                    class: if want_person.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                    aria_pressed: if want_person.as_ref() == Some(&row.id) { "true" } else { "false" },
                                    onclick: move |_| {
                                        account_pick.set(None);
                                        person_pick.set(Some(row.id.clone()));
                                        let mut r = record;
                                        r.restart();
                                    },
                                    span {
                                        span { class: "proj-row-title", "{row.title}" }
                                        span { class: "proj-row-sub", "{row.sub}" }
                                    }
                                }
                            }
                        }
                    },
                }
                }
            }
            section { class: "proj-card", aria_label: "Worker status",
                h2 { class: "proj-h2", "Worker status" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                    View::Fail(error) => rsx! {
                        if denied {
                            p { class: "proj-muted", role: "status", "{WORKER_LOCKED_TEXT}" }
                        }
                        if !denied {
                            {fail_block(error, retry_view)}
                        }
                    },
                    View::Ready(_) if mismatch => rsx! {
                        {fail_block(&mismatch_error, retry_view)}
                    },
                    View::Ready(view) => rsx! {
                        {worker_startup_detail(view)}
                        div { class: "proj-tabs", role: "group", aria_label: "Available worker actions",
                            for action in actions.clone() {
                                span { key: "{action}", class: "proj-tab proj-tab-active", "{worker_action_label(action)}" }
                            }
                        }
                        if actions.contains(&"create-worker") {
                            WorkerCreatePanel {
                                key: "worker-create-{view.company_id}-{view.context_key.as_deref().unwrap_or_default()}",
                                port: EditorPort(port.clone()),
                                view: view.clone(),
                                on_saved: reload_view,
                            }
                        }
                        if actions.contains(&"link-worker") {
                            WorkerLinkPanel {
                                key: "worker-link-{view.company_id}-{view.person.as_ref().map(|seen| seen.id.clone()).unwrap_or_default()}-v{view.person.as_ref().map(|seen| seen.version).unwrap_or(0)}",
                                port: EditorPort(port.clone()),
                                view: view.clone(),
                                on_saved: reload_view,
                            }
                        }
                        if actions.contains(&"preview-placement") {
                            WorkerPlacementPanel {
                                key: "worker-placement-{view.company_id}-{view.person.as_ref().map(|seen| seen.id.clone()).unwrap_or_default()}-v{view.person.as_ref().map(|seen| seen.version).unwrap_or(0)}-{view.context_key.as_deref().unwrap_or_default()}",
                                port: EditorPort(port.clone()),
                                view: view.clone(),
                                on_saved: reload_view,
                            }
                        }
                        if actions.contains(&"cancel-placement") {
                            WorkerCancelPanel {
                                key: "worker-cancel-{view.placement.as_ref().map(|seen| seen.id.clone()).unwrap_or_default()}-v{view.placement.as_ref().map(|seen| seen.version).unwrap_or(0)}",
                                port: EditorPort(port.clone()),
                                view: view.clone(),
                                on_saved: reload_view,
                            }
                        }
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member_page() -> MemberPage {
        MemberPage {
            items: vec![
                ProjectMember {
                    user_id: "user-1".to_owned(),
                },
                ProjectMember {
                    user_id: "user-2".to_owned(),
                },
            ],
        }
    }

    #[test]
    fn member_list_then_record_selection() {
        let page = member_page();
        let rows = member_rows(&page);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "user-1");
        assert_eq!(rows[0].sub, "Member");
        assert_eq!(
            pick_member(&page, "user-2"),
            Pick::Show("user-2".to_owned())
        );
        assert_eq!(pick_member(&page, "gone"), Pick::Missing("gone".to_owned()));
        assert!(find_member(&page, "user-1").is_some());
        assert!(find_member(&page, "gone").is_none());
        let empty = MemberPage { items: Vec::new() };
        assert!(member_rows(&empty).is_empty());
        assert_eq!(
            pick_member(&empty, "user-1"),
            Pick::Missing("user-1".to_owned())
        );
    }

    #[test]
    fn member_ids_split_trim_dedupe_and_validate() {
        assert_eq!(
            member_ids("user-1, user-2\nuser-1,, user-3 ").expect("ids"),
            vec![
                "user-1".to_owned(),
                "user-2".to_owned(),
                "user-3".to_owned()
            ]
        );
        assert!(member_ids("").expect("empty").is_empty());
        assert!(member_ids(" , \n").expect("blank").is_empty());
        assert_eq!(
            member_ids("bad\tid").expect_err("control id"),
            "Review the member list."
        );
        let long = "x".repeat(161);
        assert_eq!(
            member_ids(&long).expect_err("long id"),
            "Review the member list."
        );
    }

    #[test]
    fn roster_overcapacity_reaches_server_and_rejections_render_verbatim() {
        let text = (0..201)
            .map(|index| format!("user-{index}"))
            .collect::<Vec<String>>()
            .join(",");
        assert_eq!(member_ids(&text).expect("ids").len(), 201);
        assert_eq!(
            save_draft("project-1", "Alpha site", "", &text, 2)
                .expect("draft")
                .member_user_ids
                .len(),
            201
        );
        assert_eq!(
            create_project_draft("New site", "", &text)
                .expect("draft")
                .member_user_ids
                .len(),
            201
        );
        let over = ProjectsError::Invalid(
            "Review the project title, brief, members and version.".to_owned(),
        );
        assert_eq!(
            error_line(&over),
            "Review the project title, brief, members and version."
        );
        assert!(!held_after(true, Some(&over)));
        assert!(!outcome_unknown(&over));
        let inactive = ProjectsError::Conflict(
            "An active employee or contractor engagement and account are required in this company."
                .to_owned(),
        );
        assert_eq!(
            error_line(&inactive),
            "An active employee or contractor engagement and account are required in this company."
        );
        assert!(held_after(true, Some(&inactive)));
        assert!(!outcome_unknown(&inactive));
    }

    #[test]
    fn save_draft_builds_update_or_rejects_locally() {
        let draft = save_draft("project-1", "  Alpha site ", " Brief ", "user-1, user-2", 2)
            .expect("draft");
        assert_eq!(draft.id.as_deref(), Some("project-1"));
        assert_eq!(draft.expected_version, 2);
        assert_eq!(draft.member_user_ids, vec!["user-1", "user-2"]);
        assert_eq!(
            save_draft("project-1", " x ", "", "", 2).expect_err("short title"),
            "Enter a title of 2 to 200 characters."
        );
        assert_eq!(
            save_draft("", "Alpha site", "", "", 2).expect_err("missing id"),
            "Reload the project and try again."
        );
        assert_eq!(
            save_draft("project-1", "Alpha site", "", "", 0).expect_err("bad version"),
            "Reload the project and try again."
        );
    }

    #[test]
    fn create_project_draft_builds_create_or_rejects_locally() {
        let draft =
            create_project_draft("  New site ", " Brief ", "user-1, user-2").expect("draft");
        assert_eq!(draft.id, None);
        assert_eq!(draft.expected_version, 1);
        assert_eq!(draft.member_user_ids, vec!["user-1", "user-2"]);
        assert_eq!(
            create_project_draft("New site", "", "")
                .expect("members optional")
                .member_user_ids,
            Vec::<String>::new()
        );
        assert_eq!(
            create_project_draft(" x ", "", "").expect_err("short title"),
            "Enter a title of 2 to 200 characters."
        );
        assert_eq!(
            create_project_draft("New site", &"x".repeat(10_001), "").expect_err("long brief"),
            "Review the project brief."
        );
    }

    #[test]
    fn save_field_error_maps_each_message_to_its_field() {
        assert_eq!(
            save_field_error("Enter a title of 2 to 200 characters."),
            Some("title")
        );
        assert_eq!(save_field_error("Review the project brief."), Some("brief"));
        assert_eq!(save_field_error("Review the member list."), Some("members"));
        assert_eq!(save_field_error("Reload the project and try again."), None);
        assert_eq!(save_field_error(""), None);
    }

    #[test]
    fn save_receipt_matches_only_the_held_command() {
        let held = save_draft("project-1", "Alpha site", "Brief", "user-1", 2).expect("draft");
        let fresh = SaveReceipt {
            id: "project-1".to_owned(),
            version: 3,
        };
        assert!(save_receipt_matches(&held, &fresh));
        for done in [
            SaveReceipt {
                id: "project-1".to_owned(),
                version: 2,
            },
            SaveReceipt {
                id: "project-1".to_owned(),
                version: 4,
            },
            SaveReceipt {
                id: "project-2".to_owned(),
                version: 3,
            },
        ] {
            assert!(!save_receipt_matches(&held, &done), "{done:?}");
        }
        let created = create_project_draft("New site", "", "").expect("draft");
        let receipt = SaveReceipt {
            id: format!("project-{}", save_command_key(&created)),
            version: 1,
        };
        assert!(save_receipt_matches(&created, &receipt));
        assert!(!save_receipt_matches(
            &created,
            &SaveReceipt {
                id: receipt.id.clone(),
                version: 2,
            }
        ));
    }

    #[test]
    fn create_receipt_project_id_only_for_confirmed_create() {
        let created = create_project_draft("New site", "", "").expect("draft");
        let receipt = SaveReceipt {
            id: format!("project-{}", save_command_key(&created)),
            version: 1,
        };
        assert_eq!(
            create_receipt_project_id(&created, &receipt),
            Some(receipt.id.clone())
        );
        assert_eq!(
            create_receipt_project_id(
                &created,
                &SaveReceipt {
                    id: receipt.id.clone(),
                    version: 2,
                }
            ),
            None
        );
        assert_eq!(
            create_receipt_project_id(
                &created,
                &SaveReceipt {
                    id: "project-other".to_owned(),
                    version: 1,
                }
            ),
            None
        );
        let held = save_draft("project-1", "Alpha site", "Brief", "user-1", 2).expect("draft");
        assert_eq!(
            create_receipt_project_id(
                &held,
                &SaveReceipt {
                    id: "project-1".to_owned(),
                    version: 3,
                }
            ),
            None
        );
    }

    #[test]
    fn home_project_id_prefers_created_selection() {
        let page = ProjectPage {
            items: vec![Project {
                id: "project-first".to_owned(),
                title: "First".to_owned(),
                description: String::new(),
                owner: "user-1".to_owned(),
                state: "active".to_owned(),
                version: 1,
                updated_at: 0,
            }],
        };
        assert_eq!(
            home_project_id(Some("project-new"), &page),
            Some("project-new".to_owned())
        );
        assert_eq!(
            home_project_id(None, &page),
            Some("project-first".to_owned())
        );
        assert_eq!(
            home_project_id(Some(""), &page),
            Some("project-first".to_owned())
        );
        assert_eq!(
            home_project_id(Some("."), &page),
            Some("project-first".to_owned())
        );
        assert_eq!(
            home_project_id(Some(".."), &page),
            Some("project-first".to_owned())
        );
    }

    #[test]
    fn save_pending_stays_held_until_receipt_or_error() {
        assert!(save_pending(true, false, false));
        assert!(!save_pending(true, true, false));
        assert!(!save_pending(true, false, true));
        assert!(!save_pending(false, false, false));
    }

    #[test]
    fn save_readback_intent_only_for_the_confirmed_receipt() {
        let held = save_draft("project-1", "Alpha site", "Brief", "user-1", 2).expect("draft");
        let done = SaveReceipt {
            id: "project-1".to_owned(),
            version: 3,
        };
        assert_eq!(
            save_readback_intent(&held, &done),
            Some((done.clone(), held.clone()))
        );
        assert_eq!(
            save_readback_intent(
                &held,
                &SaveReceipt {
                    id: "project-2".to_owned(),
                    version: 3,
                }
            ),
            None
        );
        assert_eq!(
            save_readback_intent(
                &held,
                &SaveReceipt {
                    id: "project-1".to_owned(),
                    version: 2,
                }
            ),
            None
        );
        let created = create_project_draft("New site", "", "").expect("draft");
        let receipt = SaveReceipt {
            id: format!("project-{}", save_command_key(&created)),
            version: 1,
        };
        assert_eq!(
            save_readback_intent(&created, &receipt),
            Some((receipt.clone(), created.clone()))
        );
        assert_eq!(
            save_readback_intent(
                &created,
                &SaveReceipt {
                    id: receipt.id.clone(),
                    version: 2,
                }
            ),
            None
        );
    }

    #[test]
    fn member_roster_readback_line_confirms_only_the_saved_roster() {
        let held = SaveProject {
            id: Some("project-1".to_owned()),
            title: "Alpha site".to_owned(),
            description: "Brief".to_owned(),
            member_user_ids: vec![
                "user-2".to_owned(),
                "user-1".to_owned(),
                "user-2".to_owned(),
            ],
            expected_version: 3,
        };
        let receipt = SaveReceipt {
            id: "project-1".to_owned(),
            version: 4,
        };
        let page = member_page();
        let saved = Project {
            id: "project-1".to_owned(),
            title: "Alpha site".to_owned(),
            description: "Brief".to_owned(),
            owner: "owner-1".to_owned(),
            state: "active".to_owned(),
            version: 4,
            updated_at: 7,
        };
        assert_eq!(
            member_roster_readback_line(&receipt, &held, Some("owner-1"), Some(&saved), &page)
                .as_deref(),
            Some("Recorded members for project project-1: 2 assigned.")
        );
        assert_eq!(
            member_roster_readback_line(&receipt, &held, None, Some(&saved), &page).as_deref(),
            Some("Recorded members for project project-1: 2 assigned.")
        );
        assert!(member_roster_readback_line(
            &receipt,
            &held,
            Some("owner-1"),
            None,
            &page
        )
        .is_none());
        let other_project = Project {
            id: "project-2".to_owned(),
            ..saved.clone()
        };
        assert!(member_roster_readback_line(
            &receipt,
            &held,
            Some("owner-1"),
            Some(&other_project),
            &page
        )
        .is_none());
        let stale_version = Project {
            version: 3,
            ..saved.clone()
        };
        assert!(member_roster_readback_line(
            &receipt,
            &held,
            Some("owner-1"),
            Some(&stale_version),
            &page
        )
        .is_none());
        let frozen = Project {
            state: "completed".to_owned(),
            ..saved.clone()
        };
        assert!(member_roster_readback_line(
            &receipt,
            &held,
            Some("owner-1"),
            Some(&frozen),
            &page
        )
        .is_none());
        let other_owner = Project {
            owner: "owner-2".to_owned(),
            ..saved.clone()
        };
        assert!(member_roster_readback_line(
            &receipt,
            &held,
            Some("owner-1"),
            Some(&other_owner),
            &page
        )
        .is_none());
        assert!(member_roster_readback_line(
            &receipt,
            &held,
            Some(""),
            Some(&saved),
            &page
        )
        .is_none());
        let other_title = Project {
            title: "Other site".to_owned(),
            ..saved.clone()
        };
        assert!(member_roster_readback_line(
            &receipt,
            &held,
            Some("owner-1"),
            Some(&other_title),
            &page
        )
        .is_none());
        let other_brief = Project {
            description: "Other brief".to_owned(),
            ..saved.clone()
        };
        assert!(member_roster_readback_line(
            &receipt,
            &held,
            Some("owner-1"),
            Some(&other_brief),
            &page
        )
        .is_none());
        let short = MemberPage {
            items: vec![ProjectMember {
                user_id: "user-1".to_owned(),
            }],
        };
        assert!(member_roster_readback_line(
            &receipt,
            &held,
            Some("owner-1"),
            Some(&saved),
            &short
        )
        .is_none());
        let foreign = MemberPage {
            items: vec![
                ProjectMember {
                    user_id: "user-1".to_owned(),
                },
                ProjectMember {
                    user_id: "user-9".to_owned(),
                },
            ],
        };
        assert!(member_roster_readback_line(
            &receipt,
            &held,
            Some("owner-1"),
            Some(&saved),
            &foreign
        )
        .is_none());
        let stale = SaveReceipt {
            id: "project-1".to_owned(),
            version: 3,
        };
        assert!(member_roster_readback_line(
            &stale,
            &held,
            Some("owner-1"),
            Some(&saved),
            &page
        )
        .is_none());
        let mut over = held.clone();
        over.member_user_ids = (0..201).map(|index| format!("user-{index}")).collect();
        assert!(member_roster_readback_line(
            &receipt,
            &over,
            Some("owner-1"),
            Some(&saved),
            &page
        )
        .is_none());
        let empty_held = SaveProject {
            id: Some("project-1".to_owned()),
            title: "Alpha site".to_owned(),
            description: "Brief".to_owned(),
            member_user_ids: Vec::new(),
            expected_version: 3,
        };
        let empty_page = MemberPage { items: Vec::new() };
        assert_eq!(
            member_roster_readback_line(
                &receipt,
                &empty_held,
                Some("owner-1"),
                Some(&saved),
                &empty_page
            )
            .as_deref(),
            Some("Recorded members for project project-1: 0 assigned.")
        );
        assert!(member_roster_readback_line(
            &receipt,
            &empty_held,
            Some("owner-1"),
            Some(&saved),
            &page
        )
        .is_none());
    }

    #[test]
    fn save_resume_id_binds_the_held_edit_or_derived_create() {
        let held = save_draft("project-1", "Alpha site", "Brief", "user-1", 2).expect("draft");
        assert_eq!(save_resume_id(&held).as_deref(), Some("project-1"));
        let mut blank = held.clone();
        blank.id = Some(String::new());
        assert!(save_resume_id(&blank).is_none());
        let created = create_project_draft("New site", "", "").expect("draft");
        assert_eq!(
            save_resume_id(&created),
            Some(format!("project-{}", save_command_key(&created)))
        );
    }

    #[test]
    fn save_resume_receipt_only_for_the_exact_persisted_save() {
        let held = SaveProject {
            id: Some("project-1".to_owned()),
            title: "Alpha site".to_owned(),
            description: "Brief".to_owned(),
            member_user_ids: vec!["user-1".to_owned(), "user-2".to_owned()],
            expected_version: 3,
        };
        let saved = Project {
            id: "project-1".to_owned(),
            title: "Alpha site".to_owned(),
            description: "Brief".to_owned(),
            owner: "user-9".to_owned(),
            state: "active".to_owned(),
            version: 4,
            updated_at: 1,
        };
        let page = member_page();
        assert_eq!(
            save_resume_receipt(&held, &saved, &page),
            Some(SaveReceipt {
                id: "project-1".to_owned(),
                version: 4,
            })
        );
        let mut padded = held.clone();
        padded.title = "  Alpha site  ".to_owned();
        assert!(save_resume_receipt(&padded, &saved, &page).is_some());
        for current in [
            Project {
                version: 3,
                ..saved.clone()
            },
            Project {
                version: 5,
                ..saved.clone()
            },
            Project {
                id: "project-2".to_owned(),
                ..saved.clone()
            },
            Project {
                title: "Other site".to_owned(),
                ..saved.clone()
            },
            Project {
                description: "Other brief".to_owned(),
                ..saved.clone()
            },
        ] {
            assert!(save_resume_receipt(&held, &current, &page).is_none());
        }
        let short = MemberPage {
            items: vec![ProjectMember {
                user_id: "user-1".to_owned(),
            }],
        };
        assert!(save_resume_receipt(&held, &saved, &short).is_none());
        let created = create_project_draft("New site", "Brief", "user-1").expect("draft");
        let created_row = Project {
            id: format!("project-{}", save_command_key(&created)),
            title: "New site".to_owned(),
            description: "Brief".to_owned(),
            owner: "user-1".to_owned(),
            state: "active".to_owned(),
            version: 1,
            updated_at: 1,
        };
        let created_page = MemberPage {
            items: vec![ProjectMember {
                user_id: "user-1".to_owned(),
            }],
        };
        assert_eq!(
            save_resume_receipt(&created, &created_row, &created_page),
            Some(SaveReceipt {
                id: created_row.id.clone(),
                version: 1,
            })
        );
        assert!(save_resume_receipt(
            &created,
            &Project {
                version: 2,
                ..created_row.clone()
            },
            &created_page
        )
        .is_none());
        assert!(save_resume_receipt(
            &created,
            &Project {
                id: "project-other".to_owned(),
                ..created_row
            },
            &created_page
        )
        .is_none());
    }

    #[test]
    fn save_resume_row_receipt_confirms_the_row_without_the_roster() {
        let held = SaveProject {
            id: Some("project-1".to_owned()),
            title: "Alpha site".to_owned(),
            description: "Brief".to_owned(),
            member_user_ids: vec!["user-1".to_owned(), "user-2".to_owned()],
            expected_version: 2,
        };
        let saved = Project {
            id: "project-1".to_owned(),
            title: "Alpha site".to_owned(),
            description: "Brief".to_owned(),
            owner: "user-9".to_owned(),
            state: "active".to_owned(),
            version: 3,
            updated_at: 1,
        };
        assert_eq!(
            save_resume_row_receipt(&held, &saved),
            Some(SaveReceipt {
                id: "project-1".to_owned(),
                version: 3,
            })
        );
        assert!(save_resume_receipt(&held, &saved, &member_page()).is_some());
        let short = MemberPage {
            items: vec![ProjectMember {
                user_id: "user-1".to_owned(),
            }],
        };
        assert!(save_resume_receipt(&held, &saved, &short).is_none());
        for current in [
            Project {
                version: 2,
                ..saved.clone()
            },
            Project {
                version: 4,
                ..saved.clone()
            },
            Project {
                id: "project-2".to_owned(),
                ..saved.clone()
            },
            Project {
                title: "Other site".to_owned(),
                ..saved.clone()
            },
            Project {
                description: "Other brief".to_owned(),
                ..saved.clone()
            },
        ] {
            assert!(save_resume_row_receipt(&held, &current).is_none());
        }
    }

    #[test]
    fn tile_stays_loading_while_derived_source_pending() {
        let empty = MilestonePage { items: Vec::new() };
        let pending = tile(View::Ready(&empty), true, |page: &MilestonePage| {
            (page.items.len(), "Milestones in first project".to_owned())
        });
        assert_eq!(pending, ("…".to_owned(), "Loading".to_owned()));
        let ready = tile(View::Ready(&empty), false, |page: &MilestonePage| {
            (page.items.len(), "Milestones in first project".to_owned())
        });
        assert_eq!(
            ready,
            ("0".to_owned(), "Milestones in first project".to_owned())
        );
    }

    #[test]
    fn forbidden_line_uses_server_reason_and_never_retries() {
        let denied = ProjectsError::Forbidden("Purchased capability required".to_owned());
        assert_eq!(error_line(&denied), "Purchased capability required");
        assert!(!retryable(&denied));
        assert_eq!(
            error_line(&ProjectsError::Forbidden(String::new())),
            FORBIDDEN_TEXT
        );
    }

    #[test]
    fn unavailable_outcome_unknown_but_confirmed_rejections_keep_retry() {
        assert!(outcome_unknown(&ProjectsError::Unavailable(
            "connection failed".to_owned()
        )));
        assert!(!outcome_unknown(&ProjectsError::Conflict(
            "changed since loaded".to_owned()
        )));
        assert!(!outcome_unknown(&ProjectsError::Unauthorized));
        assert!(!outcome_unknown(&ProjectsError::Forbidden(
            "denied".to_owned()
        )));
        assert!(!outcome_unknown(&ProjectsError::Invalid(
            "bad title".to_owned()
        )));
        assert!(!outcome_unknown(&ProjectsError::NotFound));
        assert!(retryable(&ProjectsError::Conflict(
            "changed since loaded".to_owned()
        )));
    }

    #[test]
    fn held_task_submit_blocks_second_activation() {
        assert!(submit_held(true));
        assert!(!submit_held(false));
    }

    #[test]
    fn held_after_releases_only_definitive_rejection() {
        assert!(held_after(true, None));
        assert!(held_after(
            true,
            Some(&ProjectsError::Unavailable("connection failed".to_owned()))
        ));
        assert!(held_after(true, Some(&ProjectsError::Unauthorized)));
        assert!(held_after(
            true,
            Some(&ProjectsError::Conflict("changed since loaded".to_owned()))
        ));
        assert!(!held_after(
            true,
            Some(&ProjectsError::Invalid("bad title".to_owned()))
        ));
        assert!(!held_after(
            true,
            Some(&ProjectsError::Forbidden("denied".to_owned()))
        ));
        assert!(!held_after(true, Some(&ProjectsError::NotFound)));
        assert!(!held_after(false, None));
    }

    #[test]
    fn dependency_cycle_rejection_releases_editor_for_same_scope_retry() {
        for message in [
            "A milestone cannot depend on itself.",
            "This prerequisite would create a project dependency cycle.",
            "Prerequisites must be milestones in this project.",
            "A cancelled milestone cannot be a prerequisite.",
        ] {
            let error = ProjectsError::Invalid(message.to_owned());
            assert!(!held_after(true, Some(&error)));
            assert!(!retryable(&error));
            assert!(!outcome_unknown(&error));
            assert_eq!(error_line(&error), message);
        }
        let conflict = ProjectsError::Conflict(
            "The current milestone dependency changed. Reload it and try again.".to_owned(),
        );
        assert!(held_after(true, Some(&conflict)));
        assert!(retryable(&conflict));
        assert!(!outcome_unknown(&conflict));
        let unavailable =
            ProjectsError::Unavailable("connection failed".to_owned());
        assert!(held_after(true, Some(&unavailable)));
        assert!(outcome_unknown(&unavailable));
    }

    #[test]
    fn held_port_from_prior_scope_is_stale_and_never_replayed() {
        assert!(held_stale(Some("scope-a".to_owned()), "scope-b"));
        assert!(!held_stale(Some("scope-a".to_owned()), "scope-a"));
        assert!(!held_stale(None, "scope-b"));
    }

    #[test]
    fn receipt_mismatch_releases_held_and_offers_no_retry() {
        let error = receipt_mismatch_error();
        assert!(!held_after(true, Some(&error)));
        assert!(!retryable(&error));
        assert!(!outcome_unknown(&error));
        assert_eq!(
            error_line(&error),
            "Project save receipt mismatch. Reload and check the current state."
        );
    }

    #[test]
    fn create_reload_clears_fields_only_after_matched_receipt() {
        assert!(create_clears_on_reload(true));
        assert!(!create_clears_on_reload(false));
    }

    #[test]
    fn tab_ids_labels_and_step_wrap() {
        assert_eq!(tab_id("details"), "proj-tab-details");
        assert_eq!(tab_id("milestones"), "proj-tab-milestones");
        assert_eq!(tab_id("members"), "proj-tab-members");
        assert_eq!(tab_id("tasks"), "proj-tab-tasks");
        assert_eq!(tab_id("structure"), "proj-tab-structure");
        assert_eq!(tab_id("graph"), "proj-tab-graph");
        assert_eq!(tab_id("actuals"), "proj-tab-actuals");
        assert_eq!(tab_id("handoff"), "proj-tab-handoff");
        assert_eq!(tab_id("documents"), "proj-tab-documents");
        assert_eq!(tab_id("workers"), "proj-tab-workers");
        assert_eq!(tab_label("details"), "Details");
        assert_eq!(tab_label("milestones"), "Milestones");
        assert_eq!(tab_label("members"), "Members");
        assert_eq!(tab_label("tasks"), "Tasks");
        assert_eq!(tab_label("structure"), "Structure");
        assert_eq!(tab_label("graph"), "Graph");
        assert_eq!(tab_label("actuals"), "Actuals");
        assert_eq!(tab_label("handoff"), "Handoff");
        assert_eq!(tab_label("documents"), "Documents");
        assert_eq!(tab_label("workers"), "Workers");
        assert_eq!(
            project_tabs(),
            [
                "details",
                "milestones",
                "members",
                "tasks",
                "structure",
                "graph",
                "actuals",
                "handoff",
                "documents",
                "workers",
            ]
        );
        assert_eq!(step_tab("details", true), Some("milestones"));
        assert_eq!(step_tab("milestones", true), Some("members"));
        assert_eq!(step_tab("members", true), Some("tasks"));
        assert_eq!(step_tab("tasks", true), Some("structure"));
        assert_eq!(step_tab("structure", true), Some("graph"));
        assert_eq!(step_tab("graph", true), Some("actuals"));
        assert_eq!(step_tab("actuals", true), Some("handoff"));
        assert_eq!(step_tab("handoff", true), Some("documents"));
        assert_eq!(step_tab("documents", true), Some("workers"));
        assert_eq!(step_tab("workers", true), Some("details"));
        assert_eq!(step_tab("workers", false), Some("documents"));
        assert_eq!(step_tab("documents", false), Some("handoff"));
        assert_eq!(step_tab("handoff", false), Some("actuals"));
        assert_eq!(step_tab("actuals", false), Some("graph"));
        assert_eq!(step_tab("graph", false), Some("structure"));
        assert_eq!(step_tab("structure", false), Some("tasks"));
        assert_eq!(step_tab("tasks", false), Some("members"));
        assert_eq!(step_tab("members", false), Some("milestones"));
        assert_eq!(step_tab("milestones", false), Some("details"));
        assert_eq!(step_tab("details", false), Some("workers"));
        assert_eq!(step_tab("unknown", true), Some("milestones"));
        assert_eq!(step_tab("unknown", false), Some("workers"));
    }

    #[test]
    fn members_tab_after_saved_reload_requires_a_picked_project() {
        assert_eq!(
            members_tab_after_saved_reload(true),
            Some("members")
        );
        assert_eq!(members_tab_after_saved_reload(false), None);
        assert!(project_tabs().contains(&"members"));
        assert_eq!(tab_label("members"), "Members");
        assert_eq!(tab_id("members"), "proj-tab-members");
    }

    #[test]
    fn member_role_derives_from_project_owner() {
        let owner = ProjectMember {
            user_id: "user-1".to_owned(),
        };
        let other = ProjectMember {
            user_id: "user-2".to_owned(),
        };
        assert_eq!(member_role(&owner, Some("user-1")), Some("Project owner"));
        assert_eq!(member_role(&other, Some("user-1")), Some("Member"));
        assert_eq!(member_role(&owner, None), None);
    }

    #[test]
    fn write_denied_only_on_explicit_false_proof() {
        assert!(write_denied(Some(false)));
        assert!(!write_denied(Some(true)));
        assert!(!write_denied(None));
        let allowed = Ok(ProjectAccess {
            is_owner: true,
            can_write: true,
        });
        let denied = Ok(ProjectAccess {
            is_owner: false,
            can_write: false,
        });
        let failed: Result<ProjectAccess, ProjectsError> =
            Err(ProjectsError::Forbidden("denied".to_owned()));
        assert_eq!(access_write(Some(&allowed)), Some(true));
        assert_eq!(access_write(Some(&denied)), Some(false));
        assert_eq!(access_write(Some(&failed)), None);
        assert_eq!(access_write(None), None);
        assert!(write_denied(access_write(Some(&denied))));
        assert!(!write_denied(access_write(Some(&allowed))));
        assert!(!write_denied(access_write(Some(&failed))));
    }

    #[test]
    fn owner_write_visible_only_hides_on_explicit_member_proof() {
        let allowed = Ok(ProjectAccess {
            is_owner: true,
            can_write: true,
        });
        let denied = Ok(ProjectAccess {
            is_owner: false,
            can_write: false,
        });
        let failed: Result<ProjectAccess, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert!(owner_write_visible(Some(&allowed)));
        assert!(!owner_write_visible(Some(&denied)));
        assert!(owner_write_visible(Some(&failed)));
        assert!(owner_write_visible(None));
    }

    #[test]
    fn revoked_access_denies_cached_wbs_actions() {
        let forbidden: Result<ProjectAccess, ProjectsError> =
            Err(ProjectsError::Forbidden("revoked".to_owned()));
        let missing: Result<ProjectAccess, ProjectsError> = Err(ProjectsError::NotFound);
        let down: Result<ProjectAccess, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let allowed = Ok(ProjectAccess {
            is_owner: true,
            can_write: true,
        });
        assert!(revoked_access(Some(&forbidden)));
        assert!(revoked_access(Some(&missing)));
        assert!(!revoked_access(Some(&down)));
        assert!(!revoked_access::<ProjectAccess>(None));
        assert!(!revoked_access(Some(&allowed)));
        assert!(owner_write_visible(Some(&allowed)));
        assert!(
            !owner_write_visible(Some(&forbidden)) || revoked_access(Some(&forbidden))
        );
        assert!(
            !owner_write_visible(Some(&missing)) || revoked_access(Some(&missing))
        );
    }

    #[test]
    fn list_denied_only_hides_on_explicit_refusal() {
        let loaded: Result<Vec<String>, ProjectsError> = Ok(Vec::new());
        let forbidden: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let missing: Result<Vec<String>, ProjectsError> = Err(ProjectsError::NotFound);
        let signed_out: Result<Vec<String>, ProjectsError> = Err(ProjectsError::Unauthorized);
        let conflict: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Conflict("stale".to_owned()));
        let down: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let invalid: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Invalid("bad".to_owned()));
        assert!(!list_denied(Some(&loaded)));
        assert!(list_denied(Some(&forbidden)));
        assert!(list_denied(Some(&missing)));
        assert!(!list_denied(Some(&signed_out)));
        assert!(!list_denied(Some(&conflict)));
        assert!(!list_denied(Some(&down)));
        assert!(!list_denied(Some(&invalid)));
        assert!(!list_denied::<Vec<String>>(None));
    }

    #[test]
    fn section_fail_visible_hides_only_explicit_denial() {
        let loaded: Result<Vec<String>, ProjectsError> = Ok(Vec::new());
        let forbidden: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let missing: Result<Vec<String>, ProjectsError> = Err(ProjectsError::NotFound);
        let signed_out: Result<Vec<String>, ProjectsError> = Err(ProjectsError::Unauthorized);
        let conflict: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Conflict("stale".to_owned()));
        let down: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let invalid: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Invalid("bad".to_owned()));
        assert!(!section_fail_visible(Some(&loaded)));
        assert!(!section_fail_visible(Some(&forbidden)));
        assert!(!section_fail_visible(Some(&missing)));
        assert!(section_fail_visible(Some(&signed_out)));
        assert!(section_fail_visible(Some(&conflict)));
        assert!(section_fail_visible(Some(&down)));
        assert!(section_fail_visible(Some(&invalid)));
        assert!(!section_fail_visible::<Vec<String>>(None));
    }

    #[test]
    fn task_create_denied_only_hides_on_explicit_refusal() {
        let loaded: Result<MemberPage, ProjectsError> = Ok(member_page());
        let forbidden: Result<MemberPage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let missing: Result<MemberPage, ProjectsError> = Err(ProjectsError::NotFound);
        let signed_out: Result<MemberPage, ProjectsError> =
            Err(ProjectsError::Unauthorized);
        let conflict: Result<MemberPage, ProjectsError> =
            Err(ProjectsError::Conflict("stale".to_owned()));
        let down: Result<MemberPage, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let invalid: Result<MemberPage, ProjectsError> =
            Err(ProjectsError::Invalid("bad".to_owned()));
        assert!(!task_create_denied(Some(&loaded)));
        assert!(task_create_denied(Some(&forbidden)));
        assert!(task_create_denied(Some(&missing)));
        assert!(!task_create_denied(Some(&signed_out)));
        assert!(!task_create_denied(Some(&conflict)));
        assert!(!task_create_denied(Some(&down)));
        assert!(!task_create_denied(Some(&invalid)));
        assert!(!task_create_denied::<MemberPage>(None));
    }

    #[test]
    fn tasks_visible_clears_stale_tasks_on_failed_or_denied_detail() {
        let ok_record: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        let missing_record: Result<Option<Project>, ProjectsError> = Ok(None);
        let failed_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let denied_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let ok_list: Result<ProjectTaskPage, ProjectsError> =
            Ok(ProjectTaskPage { items: Vec::new() });
        let local_list: Result<ProjectTaskPage, ProjectsError> = Ok(ProjectTaskPage {
            items: vec![project_task("task-1", "ready", None)],
        });
        let mut foreign_task = project_task("task-2", "ready", None);
        foreign_task.project_id = Some("project-2".to_owned());
        let foreign_list: Result<ProjectTaskPage, ProjectsError> = Ok(ProjectTaskPage {
            items: vec![foreign_task.clone()],
        });
        let mixed_list: Result<ProjectTaskPage, ProjectsError> = Ok(ProjectTaskPage {
            items: vec![project_task("task-1", "ready", None), foreign_task.clone()],
        });
        let mut unbound_task = project_task("task-3", "ready", None);
        unbound_task.project_id = None;
        let unbound_list: Result<ProjectTaskPage, ProjectsError> = Ok(ProjectTaskPage {
            items: vec![unbound_task],
        });
        let denied_list: Result<ProjectTaskPage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let missing_list: Result<ProjectTaskPage, ProjectsError> = Err(ProjectsError::NotFound);
        let failed_list: Result<ProjectTaskPage, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let signed_out_list: Result<ProjectTaskPage, ProjectsError> =
            Err(ProjectsError::Unauthorized);
        assert!(tasks_visible("project-1", Some(&ok_record), Some(&ok_list)));
        assert!(tasks_visible("project-1", Some(&ok_record), Some(&local_list)));
        assert!(!tasks_visible("project-1", Some(&ok_record), Some(&foreign_list)));
        assert!(!tasks_visible("project-1", Some(&ok_record), Some(&mixed_list)));
        assert!(!tasks_visible("project-1", Some(&ok_record), Some(&unbound_list)));
        assert!(!tasks_visible("project-2", Some(&ok_record), Some(&ok_list)));
        assert!(!tasks_visible("project-1", Some(&failed_record), Some(&ok_list)));
        assert!(!tasks_visible("project-1", Some(&denied_record), Some(&ok_list)));
        assert!(!tasks_visible("project-1", Some(&ok_record), Some(&denied_list)));
        assert!(!tasks_visible("project-1", Some(&ok_record), Some(&missing_list)));
        assert!(!tasks_visible("project-1", Some(&ok_record), Some(&failed_list)));
        assert!(!tasks_visible("project-1", Some(&ok_record), Some(&signed_out_list)));
        assert!(!tasks_visible("project-1", Some(&ok_record), None));
        assert!(!tasks_visible("project-1", Some(&missing_record), Some(&ok_list)));
        assert!(!tasks_visible("project-1", None, Some(&ok_list)));
        assert!(!tasks_visible("", Some(&ok_record), Some(&ok_list)));
    }

    fn creation_workspace(
        can_create: bool,
        reason: Option<&str>,
    ) -> Result<TaskCreationWorkspace, ProjectsError> {
        Ok(TaskCreationWorkspace {
            project: proj("active", 1),
            can_create,
            reason: reason.map(str::to_owned),
            options: crate::port::TaskCreationOptions {
                people: Vec::new(),
                levels: Vec::new(),
                departments: Vec::new(),
            },
        })
    }

    #[test]
    fn task_create_allowed_comes_from_server_workspace() {
        let allowed = creation_workspace(true, None);
        let denied = creation_workspace(false, Some("Server reason."));
        let forbidden: Result<TaskCreationWorkspace, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let missing: Result<TaskCreationWorkspace, ProjectsError> =
            Err(ProjectsError::NotFound);
        let down: Result<TaskCreationWorkspace, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert!(task_create_allowed(Some(&allowed)));
        assert!(!task_create_allowed(Some(&denied)));
        assert!(!task_create_allowed(Some(&forbidden)));
        assert!(!task_create_allowed(Some(&missing)));
        assert!(!task_create_allowed(Some(&down)));
        assert!(!task_create_allowed(None));
    }

    #[test]
    fn task_workspace_visible_rejects_stale_other_project() {
        let found = creation_workspace(true, None);
        let foreign = creation_workspace(true, None).map(|mut seen| {
            seen.project.id = "project-2".to_owned();
            seen
        });
        let forbidden: Result<TaskCreationWorkspace, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert!(task_workspace_visible("project-1", Some(&found)));
        assert!(!task_workspace_visible("project-2", Some(&found)));
        assert!(!task_workspace_visible("project-1", Some(&foreign)));
        assert!(!task_workspace_visible("", Some(&found)));
        assert!(!task_workspace_visible("project-1", Some(&forbidden)));
        assert!(!task_workspace_visible("project-1", None));
    }

    #[test]
    fn task_create_denied_reason_comes_from_server_workspace() {
        let denied = creation_workspace(false, Some("Server reason."));
        let denied_without_reason = creation_workspace(false, None);
        let allowed = creation_workspace(true, None);
        let forbidden: Result<TaskCreationWorkspace, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert_eq!(
            task_create_denied_reason(Some(&denied)).as_deref(),
            Some("Server reason.")
        );
        assert_eq!(
            task_create_denied_reason(Some(&denied_without_reason)).as_deref(),
            Some(TASK_LOCKED_TEXT)
        );
        assert_eq!(task_create_denied_reason(Some(&allowed)), None);
        assert_eq!(task_create_denied_reason(Some(&forbidden)), None);
        assert_eq!(task_create_denied_reason(None), None);
    }

    fn assignee_fixture() -> TaskCreationOptions {
        TaskCreationOptions {
            people: vec![
                TaskCreationPersonOption {
                    user_id: "user-1".to_owned(),
                    legal_name: "Ada Lovelace".to_owned(),
                    department_id: Some("dept-eng".to_owned()),
                    level_id: Some("level-senior".to_owned()),
                    level_name: None,
                },
                TaskCreationPersonOption {
                    user_id: "user-2".to_owned(),
                    legal_name: "Grace Hopper".to_owned(),
                    department_id: None,
                    level_id: None,
                    level_name: Some("Lead".to_owned()),
                },
                TaskCreationPersonOption {
                    user_id: "user-3".to_owned(),
                    legal_name: "Outsider".to_owned(),
                    department_id: Some("dept-eng".to_owned()),
                    level_id: None,
                    level_name: None,
                },
                TaskCreationPersonOption {
                    user_id: "user-1".to_owned(),
                    legal_name: "Duplicate ".to_owned(),
                    department_id: None,
                    level_id: None,
                    level_name: None,
                },
                TaskCreationPersonOption {
                    user_id: "owner-1".to_owned(),
                    legal_name: "  ".to_owned(),
                    department_id: Some("dept-unknown".to_owned()),
                    level_id: Some("level-unknown".to_owned()),
                    level_name: None,
                },
            ],
            levels: vec![TaskCreationLevelOption {
                id: "level-senior".to_owned(),
                name: "Senior".to_owned(),
                rank: 3,
            }],
            departments: vec![TaskCreationDepartmentOption {
                id: "dept-eng".to_owned(),
                display_name: "Engineering".to_owned(),
            }],
        }
    }

    #[test]
    fn assignee_options_include_all_staff_and_deny_stale_ids() {
        let options = assignee_fixture();
        let got = assignee_options(&options);
        assert_eq!(
            assignee_ids(&got),
            vec!["user-1", "user-2", "user-3", "owner-1"]
        );
        assert_eq!(got[0].label, "Ada Lovelace · Engineering · Senior");
        assert_eq!(got[1].label, "Grace Hopper · Lead");
        assert_eq!(got[2].label, "Outsider · Engineering");
        assert_eq!(got[3].label, "owner-1 · dept-unknown · level-unknown");
        assert!(assignee_allowed(&got, "user-1"));
        assert!(assignee_allowed(&got, "user-3"));
        assert!(assignee_allowed(&got, "owner-1"));
        assert!(!assignee_allowed(&got, ""));
        assert!(!assignee_allowed(&got, "user-9"));
        assert_eq!(assignee_seed(&got, Some("user-3")), "user-3");
        assert_eq!(assignee_seed(&got, Some("user-9")), "user-1");
        assert_eq!(assignee_seed(&got, None), "user-1");
        let draft = create_project_task_draft(
            "project-1",
            "Pour slab",
            "",
            "user-3",
            "",
            "",
            "",
            &create_project_task_key("nonce1234"),
        )
        .expect("nonmember assignee draft");
        assert_eq!(draft.assignee_user_id, "user-3");
        let empty = TaskCreationOptions {
            people: Vec::new(),
            levels: Vec::new(),
            departments: Vec::new(),
        };
        let none = assignee_options(&empty);
        assert!(none.is_empty());
        assert!(!assignee_allowed(&none, "user-1"));
        assert_eq!(assignee_seed(&none, Some("user-1")), "");
    }

    #[test]
    fn project_assignee_options_intersect_active_staff_with_owner_and_members() {
        let options = assignee_fixture();
        let members = vec!["user-2".to_owned(), "user-3".to_owned()];
        assert_eq!(
            assignee_ids(&project_assignee_options(
                &options,
                Some("owner-1"),
                &members,
                true
            )),
            vec!["user-2", "user-3", "owner-1"]
        );
        assert_eq!(
            assignee_ids(&project_assignee_options(
                &options,
                Some("owner-1"),
                &members,
                false
            )),
            Vec::<String>::new()
        );
        assert_eq!(
            assignee_ids(&project_assignee_options(&options, None, &[], true)),
            Vec::<String>::new()
        );
        let scoped = project_assignee_options(&options, Some("owner-1"), &members, true);
        assert!(!assignee_allowed(&scoped, "user-1"));
        assert!(assignee_allowed(&scoped, "user-2"));
        assert_eq!(assignee_seed(&scoped, Some("user-1")), "user-2");
    }

    #[test]
    fn edit_assignee_seed_never_reassigns_when_current_missing_from_roster() {
        let detail = task_detail(&["edit"]);
        let roster = assignee_ids(&assignee_options(&detail.options));
        assert_eq!(
            roster,
            vec![
                "user-1".to_owned(),
                "user-2".to_owned(),
                "user-3".to_owned()
            ]
        );
        assert_eq!(edit_assignee_seed(&roster, "user-2"), "user-2");
        assert!(edit_assignee_chosen(&roster, "user-2"));
        assert!(edit_assignee_chosen(&roster, "user-3"));
        let seed = edit_assignee_seed(&roster, "user-9");
        assert_eq!(seed, "");
        assert!(!edit_assignee_chosen(&roster, &seed));
        assert!(!edit_assignee_chosen(&roster, ""));
        assert!(!edit_assignee_chosen(&roster, "user-9"));
        assert_eq!(edit_assignee_seed(&roster, ""), "");
        assert_eq!(edit_assignee_seed(&[], "user-2"), "");
        let detail = task_detail(&["edit"]);
        assert_eq!(
            update_task_draft(
                &detail,
                "Pour slab level two",
                "Site build",
                &seed,
                "",
                "",
                "",
                &update_task_key("nonce1234", 3),
            )
            .expect_err("title-only edit without a chosen assignee"),
            EDIT_ASSIGNEE_PLACEHOLDER
        );
        let kept = update_task_draft(
            &detail,
            "Pour slab level two",
            "Site build",
            &edit_assignee_seed(&roster, &detail.task.assignee_user_id),
            "",
            "",
            "",
            &update_task_key("nonce1234", 3),
        )
        .expect("current assignee kept when present in roster");
        assert_eq!(kept.assignee_user_id, "user-2");
        let chosen = update_task_draft(
            &detail,
            "Pour slab level two",
            "Site build",
            "user-1",
            "",
            "",
            "",
            &update_task_key("nonce1234", 3),
        )
        .expect("explicit assignee choice");
        assert_eq!(chosen.assignee_user_id, "user-1");
    }

    #[test]
    fn task_new_due_seed_trims_defaults_and_keeps_back_link_scoped() {
        assert_eq!(task_new_due_seed(None), "");
        assert_eq!(task_new_due_seed(Some("")), "");
        assert_eq!(task_new_due_seed(Some("   ")), "");
        assert_eq!(task_new_due_seed(Some("2026-01-15")), "2026-01-15");
        assert_eq!(task_new_due_seed(Some(" 2026-01-15 ")), "2026-01-15");
        assert_eq!(task_new_due_seed(Some("2026-13-45")), "");
        assert_eq!(task_new_due_seed(Some(" 2026-13-45 ")), "");
        assert_eq!(task_new_due_seed(Some("2026-02-29")), "");
        assert_eq!(task_new_due_seed(Some("2028-02-29")), "2028-02-29");
        let found: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        assert_eq!(
            record_section_href("acme", "project-1", "tasks", Some(&found)).as_deref(),
            Some("/holdings/acme/projects-routines/projects/project-1/tasks")
        );
        let denied: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert_eq!(record_section_href("acme", "project-1", "tasks", Some(&denied)), None);
    }

    #[test]
    fn task_new_back_href_keeps_list_exit_when_record_unavailable() {
        let root = "/holdings/acme/projects-routines/projects";
        let found: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        assert_eq!(
            task_new_back_href("acme", "project-1", Some(&found)).as_deref(),
            Some("/holdings/acme/projects-routines/projects/project-1/tasks")
        );
        let denied: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert_eq!(task_new_back_href("acme", "project-1", Some(&denied)).as_deref(), Some(root));
        let missing: Result<Option<Project>, ProjectsError> = Err(ProjectsError::NotFound);
        assert_eq!(task_new_back_href("acme", "project-1", Some(&missing)).as_deref(), Some(root));
        let gone: Result<Option<Project>, ProjectsError> = Ok(None);
        assert_eq!(task_new_back_href("acme", "project-1", Some(&gone)).as_deref(), Some(root));
        let down: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert_eq!(task_new_back_href("acme", "project-1", Some(&down)).as_deref(), Some(root));
        assert_eq!(task_new_back_href("acme", "project-2", Some(&found)).as_deref(), Some(root));
        assert_eq!(task_new_back_href("acme", "project-1", None), None);
        assert_eq!(task_new_back_href("a/b", "project-1", Some(&denied)), None);
        assert_eq!(task_new_back_href("", "project-1", Some(&denied)), None);
        assert_eq!(record_section_href("acme", "project-1", "tasks", Some(&denied)), None);
    }

    #[test]
    fn project_record_back_href_keeps_list_exit_only_for_valid_tenant_link() {
        let root = "/holdings/acme/projects-routines/projects";
        let found: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        assert_eq!(
            project_record_back_href("acme", Some(&found)).as_deref(),
            Some(root)
        );
        let denied: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert_eq!(
            project_record_back_href("acme", Some(&denied)).as_deref(),
            Some(root)
        );
        let missing: Result<Option<Project>, ProjectsError> = Err(ProjectsError::NotFound);
        assert_eq!(
            project_record_back_href("acme", Some(&missing)).as_deref(),
            Some(root)
        );
        let gone: Result<Option<Project>, ProjectsError> = Ok(None);
        assert_eq!(
            project_record_back_href("acme", Some(&gone)).as_deref(),
            Some(root)
        );
        let down: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert_eq!(
            project_record_back_href("acme", Some(&down)).as_deref(),
            Some(root)
        );
        assert_eq!(project_record_back_href("acme", None), None);
        assert_eq!(project_record_back_href("a/b", Some(&found)), None);
        assert_eq!(project_record_back_href("", Some(&found)), None);
        assert_eq!(project_record_back_href(".", Some(&found)), None);
        assert_eq!(project_record_back_href("..", Some(&found)), None);
    }

    #[test]
    fn owner_locked_visible_requires_settled_inputs_and_explicit_refusal() {
        let allowed: Result<ProjectAccess, ProjectsError> = Ok(ProjectAccess {
            is_owner: true,
            can_write: true,
        });
        let denied: Result<ProjectAccess, ProjectsError> = Ok(ProjectAccess {
            is_owner: false,
            can_write: false,
        });
        let failed_access: Result<ProjectAccess, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let denied_access: Result<ProjectAccess, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let ok_record: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        let missing_record: Result<Option<Project>, ProjectsError> = Ok(None);
        let failed_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let denied_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let missing_record_err: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::NotFound);
        assert!(!owner_locked_visible(None, None));
        assert!(!owner_locked_visible(Some(&allowed), None));
        assert!(!owner_locked_visible(None, Some(&ok_record)));
        assert!(!owner_locked_visible(Some(&denied), None));
        assert!(!owner_locked_visible(None, Some(&denied_record)));
        assert!(owner_locked_visible(Some(&denied), Some(&ok_record)));
        assert!(owner_locked_visible(Some(&allowed), Some(&denied_record)));
        assert!(owner_locked_visible(
            Some(&allowed),
            Some(&missing_record_err)
        ));
        assert!(owner_locked_visible(Some(&denied), Some(&denied_record)));
        assert!(!owner_locked_visible(Some(&allowed), Some(&ok_record)));
        assert!(!owner_locked_visible(Some(&allowed), Some(&missing_record)));
        assert!(!owner_locked_visible(Some(&allowed), Some(&failed_record)));
        assert!(!owner_locked_visible(Some(&failed_access), Some(&ok_record)));
        assert!(!owner_locked_visible(Some(&denied_access), Some(&ok_record)));
    }

    #[test]
    fn handoff_locked_visible_requires_settled_inputs_and_explicit_refusal() {
        let allowed: Result<ProjectAccess, ProjectsError> = Ok(ProjectAccess {
            is_owner: true,
            can_write: true,
        });
        let denied: Result<ProjectAccess, ProjectsError> = Ok(ProjectAccess {
            is_owner: false,
            can_write: false,
        });
        let failed_access: Result<ProjectAccess, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let ok_members: Result<MemberPage, ProjectsError> = Ok(member_page());
        let denied_members: Result<MemberPage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let failed_members: Result<MemberPage, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let ok_record: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        let failed_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let denied_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert!(!handoff_locked_visible(None, None, None));
        assert!(!handoff_locked_visible(Some(&denied), None, Some(&ok_record)));
        assert!(!handoff_locked_visible(
            Some(&denied),
            Some(&ok_members),
            None
        ));
        assert!(!handoff_locked_visible(None, Some(&denied_members), Some(&ok_record)));
        assert!(handoff_locked_visible(
            Some(&denied),
            Some(&ok_members),
            Some(&ok_record)
        ));
        assert!(handoff_locked_visible(
            Some(&allowed),
            Some(&denied_members),
            Some(&ok_record)
        ));
        assert!(handoff_locked_visible(
            Some(&allowed),
            Some(&ok_members),
            Some(&denied_record)
        ));
        assert!(!handoff_locked_visible(
            Some(&allowed),
            Some(&ok_members),
            Some(&ok_record)
        ));
        assert!(!handoff_locked_visible(
            Some(&allowed),
            Some(&failed_members),
            Some(&ok_record)
        ));
        assert!(!handoff_locked_visible(
            Some(&allowed),
            Some(&ok_members),
            Some(&failed_record)
        ));
        assert!(!handoff_locked_visible(
            Some(&failed_access),
            Some(&ok_members),
            Some(&ok_record)
        ));
    }

    #[test]
    fn project_record_visible_rejects_stale_other_project() {
        let found: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        assert!(project_record_visible("project-1", Some(&found)));
        assert!(!project_record_visible("project-2", Some(&found)));
        assert!(!project_record_visible("", Some(&found)));
        assert!(!project_record_visible("project-1", None));
        let missing: Result<Option<Project>, ProjectsError> = Ok(None);
        assert!(!project_record_visible("project-1", Some(&missing)));
        let failed: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert!(!project_record_visible("project-1", Some(&failed)));
    }

    #[test]
    fn detail_scope_changed_only_when_stamp_moves() {
        assert!(!detail_scope_changed("scope-a", "scope-a"));
        assert!(detail_scope_changed("scope-a", "scope-b"));
        assert!(detail_scope_changed("scope-a", ""));
        assert!(detail_scope_changed("", "scope-b"));
        assert!(!detail_scope_changed("", ""));
    }

    #[test]
    fn detail_reload_bind_ok_only_for_the_presenting_scope() {
        assert!(detail_reload_bind_ok("scope-a", "scope-a"));
        assert!(!detail_reload_bind_ok("scope-a", "scope-b"));
        assert!(!detail_reload_bind_ok("scope-a", ""));
        assert!(!detail_reload_bind_ok("", "scope-b"));
    }

    #[test]
    fn detail_reload_version_ok_only_for_the_confirmed_persisted_version() {
        let project = Project {
            id: "project-1".to_owned(),
            title: "Alpha site".to_owned(),
            description: "Brief".to_owned(),
            owner: "user-9".to_owned(),
            state: "active".to_owned(),
            version: 4,
            updated_at: 1,
        };
        assert!(detail_reload_version_ok(None, &project, "scope-b"));
        let expected = ("project-1".to_owned(), 4, "scope-a".to_owned());
        assert!(detail_reload_version_ok(Some(&expected), &project, "scope-a"));
        let older_confirmed = ("project-1".to_owned(), 3, "scope-a".to_owned());
        assert!(!detail_reload_version_ok(
            Some(&older_confirmed),
            &project,
            "scope-a"
        ));
        let ahead = ("project-1".to_owned(), 5, "scope-a".to_owned());
        assert!(!detail_reload_version_ok(Some(&ahead), &project, "scope-a"));
        let foreign = ("project-2".to_owned(), 4, "scope-a".to_owned());
        assert!(!detail_reload_version_ok(Some(&foreign), &project, "scope-a"));
        assert!(!detail_reload_version_ok(Some(&expected), &project, "scope-b"));
    }

    #[test]
    fn record_href_only_for_visible_matching_project() {
        let found: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        assert_eq!(
            record_href("acme", "project-1", Some(&found)).as_deref(),
            Some("/holdings/acme/projects-routines/projects/project-1")
        );
        assert_eq!(record_href("acme", "project-2", Some(&found)), None);
        assert_eq!(record_href("acme", "", Some(&found)), None);
        assert_eq!(record_href("a/b", "project-1", Some(&found)), None);
        assert_eq!(record_href("acme", "project-1", None), None);
        let missing: Result<Option<Project>, ProjectsError> = Ok(None);
        assert_eq!(record_href("acme", "project-1", Some(&missing)), None);
        let failed: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert_eq!(record_href("acme", "project-1", Some(&failed)), None);
        let denied: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert_eq!(record_href("acme", "project-1", Some(&denied)), None);
        assert_eq!(
            project_link_of("/holdings/acme/projects-routines/projects/project-1"),
            project_link("acme", "project-1")
        );
        assert_eq!(project_link(".", "project-1"), None);
        assert_eq!(project_link("..", "project-1"), None);
        assert_eq!(project_link("acme", "."), None);
        assert_eq!(project_link("acme", ".."), None);
        assert_eq!(
            project_link_of("/holdings/../projects-routines/projects/project-1"),
            None
        );
        assert_eq!(
            project_link_of("/holdings/acme/projects-routines/projects/.."),
            None
        );
    }

    #[test]
    fn record_section_selection_and_link_round_trip() {
        assert_eq!(
            record_sections(),
            ["overview", "tasks", "structure", "actuals", "handoff", "documents"]
        );
        assert_eq!(default_record_section(), "overview");
        assert_eq!(pick_record_section(""), Pick::Show("overview".to_owned()));
        assert_eq!(
            pick_record_section("tasks"),
            Pick::Show("tasks".to_owned())
        );
        assert_eq!(
            pick_record_section("documents"),
            Pick::Show("documents".to_owned())
        );
        assert_eq!(pick_record_section("bogus"), Pick::Missing("bogus".to_owned()));
        assert_eq!(
            pick_record_section("milestones"),
            Pick::Missing("milestones".to_owned())
        );
        assert_eq!(
            pick_record_section("Overview"),
            Pick::Missing("Overview".to_owned())
        );
        assert_eq!(record_section_of("handoff"), Some("handoff"));
        assert_eq!(record_section_of("handoffs"), None);
        let plain = record_link_of("/holdings/acme/projects-routines/projects/project-1")
            .expect("record link without section");
        assert_eq!(
            plain,
            ProjectRecordLink {
                slug: "acme".to_owned(),
                id: "project-1".to_owned(),
                section: "overview",
            }
        );
        for section in record_sections() {
            let link = project_record_link("acme", "project-1", section)
                .expect("supported record section");
            assert_eq!(link.section, section);
            let href = record_link_href(&link);
            assert_eq!(
                href,
                format!("/holdings/acme/projects-routines/projects/project-1/{section}")
            );
            assert_eq!(record_link_of(&href), Some(link));
        }
        assert_eq!(
            record_link_of("/holdings/acme/projects-routines/projects/project-1/bogus"),
            None
        );
        assert_eq!(
            record_link_of("/holdings/acme/projects-routines/projects/project-1/milestones"),
            None
        );
        assert_eq!(
            record_link_of("/holdings/acme/projects-routines/projects/project-1/"),
            None
        );
        let tasks_link = ProjectRecordLink {
            slug: "acme".to_owned(),
            id: "project-1".to_owned(),
            section: "tasks",
        };
        assert_eq!(
            record_link_of("/holdings/acme/projects-routines/projects/project-1/tasks?view=tasks"),
            Some(tasks_link.clone())
        );
        assert_eq!(
            record_link_of("/holdings/acme/projects-routines/projects/project-1?recordSection=tasks"),
            Some(tasks_link.clone())
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/projects-routines/projects/project-1/tasks?recordSection=tasks"
            ),
            Some(tasks_link.clone())
        );
        assert_eq!(
            record_link_of("/holdings/acme/projects-routines/projects/project-1/tasks#top"),
            Some(tasks_link)
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/projects-routines/projects/project-1/tasks?recordSection=documents"
            ),
            None
        );
        assert_eq!(
            record_link_of("/holdings/acme/projects-routines/projects/project-1?recordSection="),
            None
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/projects-routines/projects/project-1?recordSection=tasks&recordSection=tasks"
            ),
            None
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/projects-routines/projects/project-1?recordSection=bogus"
            ),
            None
        );
        assert_eq!(
            record_link_of("/holdings/acme/projects-routines/projects/a%2Fb/tasks"),
            Some(ProjectRecordLink {
                slug: "acme".to_owned(),
                id: "a/b".to_owned(),
                section: "tasks",
            })
        );
        assert_eq!(project_record_link("acme", "project-1", "bogus"), None);
        assert_eq!(project_record_link("a/b", "project-1", "tasks"), None);
        assert_eq!(project_record_link("acme", "", "tasks"), None);
    }

    #[test]
    fn wbs_href_exact_holding_route_scoped_and_denied_state() {
        let found: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        assert_eq!(
            wbs_href("acme", "project-1", Some(&found)).as_deref(),
            Some("/holdings/acme/projects-routines/projects/project-1/wbs")
        );
        assert_eq!(
            record_link_of(&wbs_href("acme", "project-1", Some(&found)).unwrap_or_default()),
            Some(ProjectRecordLink {
                slug: "acme".to_owned(),
                id: "project-1".to_owned(),
                section: "structure",
            })
        );
        assert_eq!(wbs_href("acme", "project-2", Some(&found)), None);
        assert_eq!(wbs_href("acme", "", Some(&found)), None);
        assert_eq!(wbs_href("acme", "project-1", None), None);
        assert_eq!(wbs_href("a/b", "project-1", Some(&found)), None);
        let missing: Result<Option<Project>, ProjectsError> = Ok(None);
        assert_eq!(wbs_href("acme", "project-1", Some(&missing)), None);
        let denied: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert_eq!(wbs_href("acme", "project-1", Some(&denied)), None);
    }

    #[test]
    fn record_section_href_scoped_and_denied_state() {
        let found: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        assert_eq!(
            record_section_href("acme", "project-1", "tasks", Some(&found)).as_deref(),
            Some("/holdings/acme/projects-routines/projects/project-1/tasks")
        );
        assert_eq!(
            record_section_href("acme", "project-1", "", Some(&found)).as_deref(),
            Some("/holdings/acme/projects-routines/projects/project-1/overview")
        );
        assert_eq!(record_section_href("acme", "project-1", "bogus", Some(&found)), None);
        assert_eq!(record_section_href("acme", "project-2", "tasks", Some(&found)), None);
        assert_eq!(record_section_href("acme", "project-1", "tasks", None), None);
        let missing: Result<Option<Project>, ProjectsError> = Ok(None);
        assert_eq!(
            record_section_href("acme", "project-1", "tasks", Some(&missing)),
            None
        );
        let denied: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert_eq!(
            record_section_href("acme", "project-1", "tasks", Some(&denied)),
            None
        );
        assert!(record_denied(&ProjectsError::Forbidden("no".to_owned())));
        assert!(record_denied(&ProjectsError::NotFound));
        assert!(!record_denied(&ProjectsError::Unauthorized));
        assert!(!record_denied(&ProjectsError::Invalid("bad".to_owned())));
        assert!(!record_denied(&ProjectsError::Conflict("busy".to_owned())));
        assert!(!record_denied(&ProjectsError::Unavailable(
            "down".to_owned()
        )));
        assert_eq!(
            RECORD_UNAVAILABLE_TEXT,
            "This record is unavailable in your current work scope."
        );
    }

    #[test]
    fn root_landing_authorized_unavailable_and_href_round_trip() {
        let ok: Result<ProjectPage, ProjectsError> = Ok(ProjectPage { items: Vec::new() });
        assert!(root_visible(Some(&ok)));
        assert!(!root_denied(Some(&ok)));
        let denied: Result<ProjectPage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert!(root_denied(Some(&denied)));
        assert!(!root_visible(Some(&denied)));
        let missing: Result<ProjectPage, ProjectsError> = Err(ProjectsError::NotFound);
        assert!(root_denied(Some(&missing)));
        assert!(!root_visible(Some(&missing)));
        let down: Result<ProjectPage, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert!(!root_denied(Some(&down)));
        assert!(!root_visible(Some(&down)));
        let expired: Result<ProjectPage, ProjectsError> = Err(ProjectsError::Unauthorized);
        assert!(!root_denied(Some(&expired)));
        assert!(!root_visible(Some(&expired)));
        assert!(!root_visible(None::<&Result<ProjectPage, ProjectsError>>));
        assert!(!root_denied(None::<&Result<ProjectPage, ProjectsError>>));
        assert_eq!(
            ROOT_UNAVAILABLE_TEXT,
            "This area is unavailable in your current work scope."
        );
        assert_eq!(
            projects_root_href("acme").as_deref(),
            Some("/holdings/acme/projects-routines/projects")
        );
        assert_eq!(projects_root_href(""), None);
        assert_eq!(projects_root_href("."), None);
        assert_eq!(projects_root_href(".."), None);
        assert_eq!(projects_root_href("a/b"), None);
        assert_eq!(
            projects_root_of("/holdings/acme/projects-routines/projects"),
            Some("acme".to_owned())
        );
        assert_eq!(
            projects_root_of("/holdings/acme/projects-routines"),
            Some("acme".to_owned())
        );
        assert_eq!(
            projects_root_of("/holdings/ac%2Fb/projects-routines/projects"),
            None
        );
        assert_eq!(
            projects_root_of("/holdings/acme/projects-routines/projects/project-1"),
            None
        );
        assert_eq!(
            projects_root_of("/holdings/acme/projects-routines/projects/"),
            None
        );
        assert_eq!(
            projects_root_of("/holdings/acme/projects-routines/projects?view=all"),
            None
        );
        assert_eq!(projects_root_of("/holdings//projects-routines/projects"), None);
        assert_eq!(
            projects_root_of("/holdings/./projects-routines/projects"),
            None
        );
        assert_eq!(
            projects_root_of("/holdings/../projects-routines/projects"),
            None
        );
        assert_eq!(
            projects_root_of("holdings/acme/projects-routines/projects"),
            None
        );
        assert_eq!(default_record_section(), "overview");
        assert_eq!(record_section_of("tasks"), Some("tasks"));
        assert_eq!(record_section_of("bogus"), None);
    }

    #[test]
    fn root_entry_onward_only_for_signed_in_valid_slug() {
        let ok: Result<ProjectPage, ProjectsError> = Ok(ProjectPage { items: Vec::new() });
        let expired: Result<ProjectPage, ProjectsError> = Err(ProjectsError::Unauthorized);
        let denied: Result<ProjectPage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let missing: Result<ProjectPage, ProjectsError> = Err(ProjectsError::NotFound);
        let down: Result<ProjectPage, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert_eq!(
            root_entry_href("acme", Some(&ok)).as_deref(),
            Some("/holdings/acme/projects-routines/projects")
        );
        assert_eq!(root_entry_href("acme", Some(&expired)), None);
        assert_eq!(root_entry_href("acme", Some(&denied)), None);
        assert_eq!(root_entry_href("acme", Some(&missing)), None);
        assert_eq!(root_entry_href("acme", Some(&down)), None);
        assert_eq!(root_entry_href("acme", None), None);
        assert_eq!(root_entry_href("", Some(&ok)), None);
        assert_eq!(root_entry_href(".", Some(&ok)), None);
        assert_eq!(root_entry_href("..", Some(&ok)), None);
        assert_eq!(root_entry_href("a/b", Some(&ok)), None);
        assert_eq!(root_entry_href("a\u{1f}b", Some(&ok)), None);
        assert_eq!(root_entry_href("a/b", Some(&expired)), None);
    }

    #[test]
    fn worker_prepare_href_only_for_available_preparable_view() {
        let ready: Result<WorkerStartupView, ProjectsError> = Ok(worker_view());
        assert_eq!(
            worker_prepare_href("acme", Some(&ready)).as_deref(),
            Some("/holdings/acme/projects-routines/projects/settings/workers")
        );
        let mut cannot_prepare = worker_view();
        cannot_prepare.can_prepare = false;
        let cannot_prepare: Result<WorkerStartupView, ProjectsError> = Ok(cannot_prepare);
        assert_eq!(worker_prepare_href("acme", Some(&cannot_prepare)), None);
        let mut unavailable = worker_view();
        unavailable.available = false;
        let unavailable: Result<WorkerStartupView, ProjectsError> = Ok(unavailable);
        assert_eq!(worker_prepare_href("acme", Some(&unavailable)), None);
        let denied: Result<WorkerStartupView, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert_eq!(worker_prepare_href("acme", Some(&denied)), None);
        assert_eq!(worker_prepare_href("acme", None), None);
        assert_eq!(worker_prepare_href("", Some(&ready)), None);
        assert_eq!(worker_prepare_href("..", Some(&ready)), None);
        assert_eq!(worker_prepare_href("a/b", Some(&ready)), None);
        assert_eq!(worker_prepare_href("a\u{1f}b", Some(&ready)), None);
    }

    #[test]
    fn root_gate_fail_precedes_invalid_slug() {
        let ok: Result<ProjectPage, ProjectsError> = Ok(ProjectPage { items: Vec::new() });
        let expired: Result<ProjectPage, ProjectsError> = Err(ProjectsError::Unauthorized);
        let denied: Result<ProjectPage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let missing: Result<ProjectPage, ProjectsError> = Err(ProjectsError::NotFound);
        let down: Result<ProjectPage, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert_eq!(
            root_gate("", Some(&expired)),
            RootGate::Fail(&ProjectsError::Unauthorized)
        );
        assert_eq!(
            root_gate("a/b", Some(&expired)),
            RootGate::Fail(&ProjectsError::Unauthorized)
        );
        assert_eq!(
            root_gate(".", Some(&expired)),
            RootGate::Fail(&ProjectsError::Unauthorized)
        );
        assert_eq!(
            root_gate("..", Some(&down)),
            RootGate::Fail(&ProjectsError::Unavailable("down".to_owned()))
        );
        assert_eq!(root_gate("", Some(&ok)), RootGate::Unavailable);
        assert_eq!(root_gate(".", Some(&ok)), RootGate::Unavailable);
        assert_eq!(root_gate("..", Some(&ok)), RootGate::Unavailable);
        assert_eq!(root_gate("acme", Some(&denied)), RootGate::Unavailable);
        assert_eq!(root_gate("acme", Some(&missing)), RootGate::Unavailable);
        assert_eq!(root_gate("acme", Some(&ok)), RootGate::Show);
        assert_eq!(
            root_gate("acme", None::<&Result<ProjectPage, ProjectsError>>),
            RootGate::Show
        );
        assert_eq!(
            root_gate("", None::<&Result<ProjectPage, ProjectsError>>),
            RootGate::Unavailable
        );
    }

    #[test]
    fn root_unavailable_error_only_for_denied() {
        let ok: Result<ProjectPage, ProjectsError> = Ok(ProjectPage { items: Vec::new() });
        let denied: Result<ProjectPage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let missing: Result<ProjectPage, ProjectsError> = Err(ProjectsError::NotFound);
        let expired: Result<ProjectPage, ProjectsError> = Err(ProjectsError::Unauthorized);
        let down: Result<ProjectPage, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert_eq!(root_gate("acme", Some(&denied)), RootGate::Unavailable);
        assert_eq!(
            root_unavailable_error(Some(&denied)),
            Some(&ProjectsError::Forbidden("no".to_owned()))
        );
        assert_eq!(root_gate("acme", Some(&missing)), RootGate::Unavailable);
        assert_eq!(
            root_unavailable_error(Some(&missing)),
            Some(&ProjectsError::NotFound)
        );
        assert_eq!(root_gate("", Some(&ok)), RootGate::Unavailable);
        assert_eq!(root_unavailable_error(Some(&ok)), None);
        assert_eq!(
            root_gate("", None::<&Result<ProjectPage, ProjectsError>>),
            RootGate::Unavailable
        );
        assert_eq!(
            root_unavailable_error(None::<&Result<ProjectPage, ProjectsError>>),
            None
        );
        assert_eq!(root_unavailable_error(Some(&expired)), None);
        assert_eq!(root_unavailable_error(Some(&down)), None);
    }

    #[test]
    fn milestones_visible_clears_stale_list_on_mismatched_record() {
        let ok_record: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        let missing_record: Result<Option<Project>, ProjectsError> = Ok(None);
        let failed_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let denied_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let ok_list: Result<MilestonePage, ProjectsError> =
            Ok(MilestonePage { items: Vec::new() });
        let local_list: Result<MilestonePage, ProjectsError> = Ok(MilestonePage {
            items: vec![mile("planned", 1)],
        });
        let mut foreign_mile = mile("planned", 1);
        foreign_mile.id = "milestone-2".to_owned();
        foreign_mile.project_id = "project-2".to_owned();
        let foreign_list: Result<MilestonePage, ProjectsError> = Ok(MilestonePage {
            items: vec![foreign_mile.clone()],
        });
        let mixed_list: Result<MilestonePage, ProjectsError> = Ok(MilestonePage {
            items: vec![mile("planned", 1), foreign_mile],
        });
        let denied_list: Result<MilestonePage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let failed_list: Result<MilestonePage, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert!(milestones_visible("project-1", Some(&ok_record), Some(&ok_list)));
        assert!(milestones_visible(
            "project-1",
            Some(&ok_record),
            Some(&local_list)
        ));
        assert!(!milestones_visible(
            "project-1",
            Some(&ok_record),
            Some(&foreign_list)
        ));
        assert!(!milestones_visible(
            "project-1",
            Some(&ok_record),
            Some(&mixed_list)
        ));
        assert!(!milestones_visible(
            "project-2",
            Some(&ok_record),
            Some(&ok_list)
        ));
        assert!(!milestones_visible(
            "project-1",
            Some(&failed_record),
            Some(&ok_list)
        ));
        assert!(!milestones_visible(
            "project-1",
            Some(&denied_record),
            Some(&ok_list)
        ));
        assert!(!milestones_visible(
            "project-1",
            Some(&ok_record),
            Some(&denied_list)
        ));
        assert!(!milestones_visible(
            "project-1",
            Some(&ok_record),
            Some(&failed_list)
        ));
        assert!(!milestones_visible("project-1", Some(&ok_record), None));
        assert!(!milestones_visible(
            "project-1",
            Some(&missing_record),
            Some(&ok_list)
        ));
        assert!(!milestones_visible("project-1", None, Some(&ok_list)));
        assert!(!milestones_visible("", Some(&ok_record), Some(&ok_list)));
    }

    #[test]
    fn wbs_visible_rejects_foreign_duplicate_or_dangling_milestones() {
        fn wbs_of(milestones: Vec<Milestone>) -> Result<Option<Wbs>, ProjectsError> {
            Ok(Some(Wbs {
                project: proj("active", 1),
                milestones,
            }))
        }
        let mut frame = mile("planned", 1);
        frame.id = "milestone-2".to_owned();
        frame.title = "Frame".to_owned();
        let mut dependent = mile("planned", 1);
        dependent.depends_on = vec!["Frame".to_owned()];
        dependent.blocked_by = vec!["Frame".to_owned()];
        let mut foreign = mile("planned", 1);
        foreign.id = "milestone-9".to_owned();
        foreign.project_id = "project-2".to_owned();
        let mut dangling = mile("planned", 1);
        dangling.id = "milestone-3".to_owned();
        dangling.depends_on = vec!["Ghost".to_owned()];
        let mut unblocked = mile("planned", 1);
        unblocked.id = "milestone-4".to_owned();
        unblocked.depends_on = vec!["Frame".to_owned()];
        unblocked.blocked_by = vec!["Ghost".to_owned()];
        let mut self_dependent = mile("planned", 1);
        self_dependent.depends_on = vec![self_dependent.title.clone()];
        let mut twin = mile("planned", 1);
        twin.id = "milestone-5".to_owned();
        let oversized: Vec<Milestone> = (0..1001)
            .map(|index| {
                let mut row = mile("planned", 1);
                row.id = format!("milestone-{index}");
                row
            })
            .collect();
        let ok = wbs_of(vec![dependent, frame.clone()]);
        let empty = wbs_of(Vec::new());
        let foreign_wbs = wbs_of(vec![foreign]);
        let duplicate = wbs_of(vec![mile("planned", 1), mile("planned", 1)]);
        let dangling_wbs = wbs_of(vec![dangling, frame.clone()]);
        let unblocked_wbs = wbs_of(vec![unblocked, frame]);
        let self_wbs = wbs_of(vec![self_dependent.clone()]);
        let twin_wbs = wbs_of(vec![self_dependent, twin]);
        let oversized_wbs = wbs_of(oversized);
        let missing: Result<Option<Wbs>, ProjectsError> = Ok(None);
        let denied: Result<Option<Wbs>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let failed: Result<Option<Wbs>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert!(wbs_visible("project-1", Some(&ok)));
        assert!(wbs_visible("project-1", Some(&twin_wbs)));
        assert!(wbs_visible("project-1", Some(&empty)));
        assert!(!wbs_visible("project-1", Some(&foreign_wbs)));
        assert!(!wbs_visible("project-2", Some(&ok)));
        assert!(!wbs_visible("project-1", Some(&duplicate)));
        assert!(!wbs_visible("project-1", Some(&dangling_wbs)));
        assert!(!wbs_visible("project-1", Some(&self_wbs)));
        assert!(!wbs_visible("project-1", Some(&unblocked_wbs)));
        assert!(!wbs_visible("project-1", Some(&oversized_wbs)));
        assert!(!wbs_visible("project-1", Some(&missing)));
        assert!(!wbs_visible("project-1", Some(&denied)));
        assert!(!wbs_visible("project-1", Some(&failed)));
        assert!(!wbs_visible("project-1", None));
        assert!(!wbs_visible("", Some(&ok)));
    }

    #[test]
    fn handoffs_visible_clears_stale_list_on_mismatched_record() {
        let ok_record: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        let missing_record: Result<Option<Project>, ProjectsError> = Ok(None);
        let failed_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let denied_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let ok_list: Result<HandoffPage, ProjectsError> =
            Ok(HandoffPage { items: Vec::new() });
        let local_list: Result<HandoffPage, ProjectsError> = Ok(HandoffPage {
            items: vec![hoff("pending", true, false, true)],
        });
        let mut foreign_hoff = hoff("pending", true, false, true);
        foreign_hoff.id = "handoff-2".to_owned();
        foreign_hoff.project_id = "project-2".to_owned();
        let foreign_list: Result<HandoffPage, ProjectsError> = Ok(HandoffPage {
            items: vec![foreign_hoff.clone()],
        });
        let mixed_list: Result<HandoffPage, ProjectsError> = Ok(HandoffPage {
            items: vec![hoff("pending", true, false, true), foreign_hoff],
        });
        let denied_list: Result<HandoffPage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let failed_list: Result<HandoffPage, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert!(handoffs_visible("project-1", Some(&ok_record), Some(&ok_list)));
        assert!(handoffs_visible(
            "project-1",
            Some(&ok_record),
            Some(&local_list)
        ));
        assert!(!handoffs_visible(
            "project-1",
            Some(&ok_record),
            Some(&foreign_list)
        ));
        assert!(!handoffs_visible(
            "project-1",
            Some(&ok_record),
            Some(&mixed_list)
        ));
        assert!(!handoffs_visible(
            "project-2",
            Some(&ok_record),
            Some(&ok_list)
        ));
        assert!(!handoffs_visible(
            "project-1",
            Some(&failed_record),
            Some(&ok_list)
        ));
        assert!(!handoffs_visible(
            "project-1",
            Some(&denied_record),
            Some(&ok_list)
        ));
        assert!(!handoffs_visible(
            "project-1",
            Some(&ok_record),
            Some(&denied_list)
        ));
        assert!(!handoffs_visible(
            "project-1",
            Some(&ok_record),
            Some(&failed_list)
        ));
        assert!(!handoffs_visible("project-1", Some(&ok_record), None));
        assert!(!handoffs_visible(
            "project-1",
            Some(&missing_record),
            Some(&ok_list)
        ));
        assert!(!handoffs_visible("project-1", None, Some(&ok_list)));
        assert!(!handoffs_visible("", Some(&ok_record), Some(&ok_list)));
    }

    #[test]
    fn actuals_visible_clears_stale_lists_on_cross_project_rows() {
        let mut foreign_log = log("submitted", 1, false, true);
        foreign_log.id = "log-2".to_owned();
        foreign_log.project_id = "project-2".to_owned();
        let own_logs: Result<WorkLogPage, ProjectsError> = Ok(WorkLogPage {
            items: vec![log("submitted", 1, false, true)],
        });
        let foreign_logs: Result<WorkLogPage, ProjectsError> = Ok(WorkLogPage {
            items: vec![foreign_log.clone()],
        });
        let mixed_logs: Result<WorkLogPage, ProjectsError> = Ok(WorkLogPage {
            items: vec![log("submitted", 1, false, true), foreign_log],
        });
        let denied_logs: Result<WorkLogPage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let ok_record: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        let missing_record: Result<Option<Project>, ProjectsError> = Ok(None);
        let failed_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let denied_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let stale_record: Result<Option<Project>, ProjectsError> = Ok(Some(Project {
            id: "project-2".to_owned(),
            ..proj("active", 1)
        }));
        assert!(work_logs_visible(
            "project-1",
            Some(&ok_record),
            Some(&own_logs)
        ));
        assert!(!work_logs_visible(
            "project-1",
            Some(&ok_record),
            Some(&foreign_logs)
        ));
        assert!(!work_logs_visible(
            "project-1",
            Some(&ok_record),
            Some(&mixed_logs)
        ));
        assert!(!work_logs_visible(
            "project-2",
            Some(&ok_record),
            Some(&own_logs)
        ));
        assert!(!work_logs_visible(
            "project-1",
            Some(&ok_record),
            Some(&denied_logs)
        ));
        assert!(!work_logs_visible("project-1", Some(&ok_record), None));
        assert!(!work_logs_visible("", Some(&ok_record), Some(&own_logs)));
        assert!(!work_logs_visible(
            "project-1",
            Some(&missing_record),
            Some(&own_logs)
        ));
        assert!(!work_logs_visible(
            "project-1",
            Some(&failed_record),
            Some(&own_logs)
        ));
        assert!(!work_logs_visible(
            "project-1",
            Some(&denied_record),
            Some(&own_logs)
        ));
        assert!(!work_logs_visible(
            "project-1",
            Some(&stale_record),
            Some(&own_logs)
        ));
        assert!(!work_logs_visible("project-1", None, Some(&own_logs)));
        let mut foreign_alloc = alloc("100");
        foreign_alloc.id = "alloc-2".to_owned();
        foreign_alloc.project_id = "project-2".to_owned();
        let own_costs: Result<CostAllocationPage, ProjectsError> = Ok(CostAllocationPage {
            items: vec![alloc("100")],
        });
        let foreign_costs: Result<CostAllocationPage, ProjectsError> = Ok(CostAllocationPage {
            items: vec![foreign_alloc.clone()],
        });
        let mixed_costs: Result<CostAllocationPage, ProjectsError> = Ok(CostAllocationPage {
            items: vec![alloc("100"), foreign_alloc],
        });
        let denied_costs: Result<CostAllocationPage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert!(cost_allocations_visible(
            "project-1",
            Some(&ok_record),
            Some(&own_costs)
        ));
        assert!(!cost_allocations_visible(
            "project-1",
            Some(&ok_record),
            Some(&foreign_costs)
        ));
        assert!(!cost_allocations_visible(
            "project-1",
            Some(&ok_record),
            Some(&mixed_costs)
        ));
        assert!(!cost_allocations_visible(
            "project-2",
            Some(&ok_record),
            Some(&own_costs)
        ));
        assert!(!cost_allocations_visible(
            "project-1",
            Some(&ok_record),
            Some(&denied_costs)
        ));
        assert!(!cost_allocations_visible(
            "project-1",
            Some(&ok_record),
            None
        ));
        assert!(!cost_allocations_visible(
            "",
            Some(&ok_record),
            Some(&own_costs)
        ));
        assert!(!cost_allocations_visible(
            "project-1",
            Some(&missing_record),
            Some(&own_costs)
        ));
        assert!(!cost_allocations_visible(
            "project-1",
            Some(&failed_record),
            Some(&own_costs)
        ));
        assert!(!cost_allocations_visible(
            "project-1",
            Some(&denied_record),
            Some(&own_costs)
        ));
        assert!(!cost_allocations_visible(
            "project-1",
            Some(&stale_record),
            Some(&own_costs)
        ));
        assert!(!cost_allocations_visible(
            "project-1",
            None,
            Some(&own_costs)
        ));
        let own_sources: Result<CostSourcePage, ProjectsError> = Ok(CostSourcePage {
            items: vec![source("9000", "90")],
        });
        let denied_sources: Result<CostSourcePage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        assert!(cost_sources_visible(
            "project-1",
            Some(&ok_record),
            Some(&own_sources)
        ));
        assert!(!cost_sources_visible(
            "project-1",
            Some(&ok_record),
            Some(&denied_sources)
        ));
        assert!(!cost_sources_visible("project-1", Some(&ok_record), None));
        assert!(!cost_sources_visible(
            "",
            Some(&ok_record),
            Some(&own_sources)
        ));
        assert!(!cost_sources_visible(
            "project-1",
            Some(&missing_record),
            Some(&own_sources)
        ));
        assert!(!cost_sources_visible(
            "project-1",
            Some(&failed_record),
            Some(&own_sources)
        ));
        assert!(!cost_sources_visible(
            "project-1",
            Some(&denied_record),
            Some(&own_sources)
        ));
        assert!(!cost_sources_visible(
            "project-1",
            Some(&stale_record),
            Some(&own_sources)
        ));
        assert!(!cost_sources_visible(
            "project-1",
            None,
            Some(&own_sources)
        ));
    }

    #[test]
    fn worker_denied_only_hides_on_explicit_refusal() {
        let loaded: Result<Vec<String>, ProjectsError> = Ok(Vec::new());
        let forbidden: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let missing: Result<Vec<String>, ProjectsError> = Err(ProjectsError::NotFound);
        let signed_out: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Unauthorized);
        let conflict: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Conflict("stale".to_owned()));
        let down: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let invalid: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Invalid("bad".to_owned()));
        assert!(!worker_denied(Some(&loaded)));
        assert!(worker_denied(Some(&forbidden)));
        assert!(worker_denied(Some(&missing)));
        assert!(!worker_denied(Some(&signed_out)));
        assert!(!worker_denied(Some(&conflict)));
        assert!(!worker_denied(Some(&down)));
        assert!(!worker_denied(Some(&invalid)));
        assert!(!worker_denied::<Vec<String>>(None));
    }

    #[test]
    fn worker_searches_hidden_for_unavailable_and_refused() {
        let mut unavailable = worker_view();
        unavailable.available = false;
        unavailable.can_prepare = false;
        unavailable.can_link = false;
        unavailable.can_preview_placement = false;
        unavailable.can_submit_placement = false;
        unavailable.can_cancel_placement = false;
        unavailable.readiness = "schema-required".to_owned();
        let ready: Result<WorkerStartupView, ProjectsError> = Ok(worker_view());
        let locked: Result<WorkerStartupView, ProjectsError> = Ok(unavailable.clone());
        let refused: Result<WorkerStartupView, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let down: Result<WorkerStartupView, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert!(worker_searches_visible(Some(&ready)));
        assert!(!worker_searches_visible(Some(&locked)));
        assert!(!worker_searches_visible(Some(&refused)));
        assert!(!worker_searches_visible(Some(&down)));
        assert!(!worker_searches_visible(None));
        assert!(unavailable.account.is_some());
        assert!(worker_actions(&unavailable).is_empty());
        let mut flagged = unavailable.clone();
        flagged.can_prepare = true;
        flagged.can_link = true;
        flagged.can_preview_placement = true;
        flagged.can_submit_placement = true;
        flagged.can_cancel_placement = true;
        assert!(worker_actions(&flagged).is_empty());
        assert!(!worker_searches_visible(Some(&Ok(flagged))));
        assert_eq!(
            worker_readiness_text(&unavailable.readiness),
            "Worker preparation is not ready. Contact your administrator to finish setup."
        );
    }

    #[test]
    fn worker_view_matches_only_the_requested_selection() {
        let view = worker_view();
        assert!(worker_view_matches(&view, None, None));
        assert!(worker_view_matches(
            &view,
            Some("account-1"),
            Some("person-1")
        ));
        assert!(worker_view_matches(&view, Some("account-1"), None));
        assert!(worker_view_matches(&view, None, Some("person-1")));
        assert!(!worker_view_matches(
            &view,
            Some("account-9"),
            Some("person-1")
        ));
        assert!(!worker_view_matches(
            &view,
            Some("account-1"),
            Some("person-9")
        ));
        assert!(!worker_view_matches(
            &view,
            Some("account-9"),
            Some("person-9")
        ));
        let mut missing_person = worker_view();
        missing_person.person = None;
        missing_person.readiness = "person-required".to_owned();
        assert!(worker_view_matches(
            &missing_person,
            None,
            Some("person-9")
        ));
        assert!(worker_view_matches(
            &missing_person,
            Some("account-1"),
            Some("person-9")
        ));
        missing_person.readiness = "ready".to_owned();
        assert!(!worker_view_matches(
            &missing_person,
            None,
            Some("person-9")
        ));
        missing_person.readiness = "link-required".to_owned();
        assert!(!worker_view_matches(
            &missing_person,
            None,
            Some("person-9")
        ));
        let mut missing_account = worker_view();
        missing_account.account = None;
        missing_account.person = None;
        missing_account.readiness = "account-required".to_owned();
        assert!(worker_view_matches(
            &missing_account,
            Some("account-9"),
            Some("person-9")
        ));
        missing_account.readiness = "schema-required".to_owned();
        assert!(worker_view_matches(
            &missing_account,
            None,
            Some("person-9")
        ));
        assert!(!worker_view_matches(
            &missing_account,
            Some("account-9"),
            None
        ));
        missing_account.readiness = "person-required".to_owned();
        assert!(!worker_view_matches(
            &missing_account,
            Some("account-9"),
            None
        ));
        let failure = worker_mismatch_error();
        assert!(retryable(&failure));
        assert!(outcome_unknown(&failure));
        assert_eq!(
            error_line(&failure),
            "malformed worker startup row in projects response"
        );
    }

    #[test]
    fn project_edit_denied_locks_on_write_roster_or_record_refusal_only() {
        let ok_members: Result<MemberPage, ProjectsError> = Ok(member_page());
        let ok_record: Result<Option<Project>, ProjectsError> = Ok(Some(proj("active", 1)));
        let missing_record: Result<Option<Project>, ProjectsError> = Ok(None);
        let forbidden_members: Result<MemberPage, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let missing_members: Result<MemberPage, ProjectsError> = Err(ProjectsError::NotFound);
        let down_members: Result<MemberPage, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        let signed_out_members: Result<MemberPage, ProjectsError> =
            Err(ProjectsError::Unauthorized);
        let forbidden_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Forbidden("no".to_owned()));
        let down_record: Result<Option<Project>, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert!(!project_edit_denied(
            Some(true),
            Some(&ok_members),
            Some(&ok_record)
        ));
        assert!(!project_edit_denied(
            Some(true),
            Some(&ok_members),
            Some(&missing_record)
        ));
        assert!(!project_edit_denied(None, Some(&ok_members), Some(&ok_record)));
        assert!(project_edit_denied(
            Some(false),
            Some(&ok_members),
            Some(&ok_record)
        ));
        assert!(project_edit_denied(
            Some(true),
            Some(&forbidden_members),
            Some(&ok_record)
        ));
        assert!(project_edit_denied(
            Some(true),
            Some(&missing_members),
            Some(&ok_record)
        ));
        assert!(!project_edit_denied(
            Some(true),
            Some(&down_members),
            Some(&ok_record)
        ));
        assert!(!project_edit_denied(
            Some(true),
            Some(&signed_out_members),
            Some(&ok_record)
        ));
        assert!(project_edit_denied(
            Some(true),
            Some(&ok_members),
            Some(&forbidden_record)
        ));
        assert!(!project_edit_denied(
            Some(true),
            Some(&ok_members),
            Some(&down_record)
        ));
        assert!(!project_edit_denied(Some(true), None, None));
        assert!(project_edit_denied(Some(false), None, None));
    }

    #[test]
    fn graph_cost_locked_follows_finance_read_gate() {
        let mut graph = ProjectGraph {
            project: proj("active", 1),
            packages: Vec::new(),
            tasks: Vec::new(),
            actuals: Vec::new(),
            edges: Vec::new(),
            unassigned_tasks: Vec::new(),
            can_read_costs: false,
            is_project_owner: false,
            totals: crate::port::GraphTotals {
                approved_minutes: 0,
                cost_by_currency: Vec::new(),
            },
        };
        assert!(graph_cost_locked(&graph));
        graph.can_read_costs = true;
        assert!(!graph_cost_locked(&graph));
    }

    #[test]
    fn access_owner_reads_is_owner_independent_of_can_write() {
        let owner_no_write = Ok(ProjectAccess {
            is_owner: true,
            can_write: false,
        });
        let member = Ok(ProjectAccess {
            is_owner: false,
            can_write: false,
        });
        let failed: Result<ProjectAccess, ProjectsError> =
            Err(ProjectsError::Unavailable("down".to_owned()));
        assert_eq!(access_owner(Some(&owner_no_write)), Some(true));
        assert_eq!(access_owner(Some(&member)), Some(false));
        assert_eq!(access_owner(Some(&failed)), None);
        assert_eq!(access_owner(None), None);
    }

    #[test]
    fn linkable_options_split_work_log_owner_from_cost_finance() {
        let sources = vec![
            ActualOption {
                kind: "work_log",
                id: "log-1".to_owned(),
                version: 2,
            },
            ActualOption {
                kind: "cost_allocation",
                id: "cost-1".to_owned(),
                version: 3,
            },
        ];
        assert_eq!(linkable_actual_options(&sources, Some(true)).len(), 2);
        assert_eq!(linkable_actual_options(&sources, None).len(), 2);
        let member = linkable_actual_options(&sources, Some(false));
        assert_eq!(member.len(), 1);
        assert_eq!(member[0].kind, "cost_allocation");
        assert_eq!(member[0].id, "cost-1");
        assert!(linkable_actual_options(&[], Some(false)).is_empty());
        assert!(linkable_actual_options(&[], Some(true)).is_empty());
    }

    fn gtask(id: &str, version: i64, milestone: Option<&str>, binding: Option<i64>) -> GraphTask {
        GraphTask {
            id: id.to_owned(),
            title: format!("Work {id}"),
            state: "ready".to_owned(),
            version,
            assignee_user_id: "user-2".to_owned(),
            milestone_id: milestone.map(|found| found.to_owned()),
            binding_version: binding,
        }
    }

    #[test]
    fn assign_options_follow_graph_binding() {
        let graph = ProjectGraph {
            project: proj("active", 1),
            packages: Vec::new(),
            tasks: vec![
                gtask("task-1", 2, None, None),
                gtask("task-2", 3, Some("ms-2"), Some(2)),
                gtask("task-3", 1, Some("milestone-1"), Some(1)),
                gtask("task-4", 1, Some("milestone-1"), None),
                gtask("", 1, None, None),
            ],
            actuals: Vec::new(),
            edges: Vec::new(),
            unassigned_tasks: Vec::new(),
            can_read_costs: false,
            is_project_owner: true,
            totals: crate::port::GraphTotals {
                approved_minutes: 0,
                cost_by_currency: Vec::new(),
            },
        };
        let assign = assign_options(&graph, "milestone-1");
        assert_eq!(
            assign
                .iter()
                .map(|option| (option.id.as_str(), option.binding_version))
                .collect::<Vec<_>>(),
            vec![("task-1", 0), ("task-2", 2)]
        );
        assert_eq!(assign[0].version, 2);
        assert_eq!(assign[1].version, 3);
        let unassign = unassign_options(&graph, "milestone-1");
        assert_eq!(
            unassign
                .iter()
                .map(|option| (option.id.as_str(), option.binding_version))
                .collect::<Vec<_>>(),
            vec![("task-3", 1)]
        );
        assert!(find_task_option(&assign, "task-2").is_some());
        assert!(find_task_option(&assign, "task-3").is_none());
        assert!(find_task_option(&unassign, "task-3").is_some());
        assert!(!graph_scoped(&graph, "project-2"));
        assert!(graph_scoped(&graph, "project-1"));
    }

    #[test]
    fn graph_detail_hrefs_are_scoped_to_rendered_nodes() {
        let mut milestone = mile("planned", 2);
        milestone.project_id = "project-1".to_owned();
        let graph = ProjectGraph {
            project: proj("active", 1),
            packages: vec![GraphPackage {
                milestone,
                wbs: "1".to_owned(),
                depth: 0,
                tasks: vec![gtask("task-9", 1, None, None)],
                approved_minutes: 0,
                cost_by_currency: Vec::new(),
            }],
            tasks: Vec::new(),
            actuals: vec![
                GraphActual {
                    id: "actual-work".to_owned(),
                    milestone_id: "milestone-1".to_owned(),
                    source_kind: "work_log".to_owned(),
                    source_id: "log-1".to_owned(),
                    source_version: 1,
                    minutes: Some(30),
                    amount_minor: None,
                    currency: None,
                    user_id: None,
                    current_source_version: 1,
                    source_state: "submitted".to_owned(),
                    journal_status: None,
                    journal_id: None,
                },
                GraphActual {
                    id: "actual-cost".to_owned(),
                    milestone_id: "milestone-1".to_owned(),
                    source_kind: "cost_allocation".to_owned(),
                    source_id: "cost-1".to_owned(),
                    source_version: 1,
                    minutes: None,
                    amount_minor: Some(100),
                    currency: Some("THB".to_owned()),
                    user_id: None,
                    current_source_version: 1,
                    source_state: "draft".to_owned(),
                    journal_status: None,
                    journal_id: None,
                },
            ],
            edges: Vec::new(),
            unassigned_tasks: vec![gtask("task-free", 1, None, None)],
            can_read_costs: false,
            is_project_owner: true,
            totals: crate::port::GraphTotals {
                approved_minutes: 0,
                cost_by_currency: Vec::new(),
            },
        };
        assert_eq!(
            graph_package_href("acme", &graph, "project-1", "milestone-1").as_deref(),
            Some("/holdings/acme/projects-routines/projects/project-1/structure")
        );
        assert_eq!(
            graph_task_href("acme", &graph, "project-1", "task-9").as_deref(),
            Some("/holdings/acme/projects-routines/projects/project-1/tasks")
        );
        assert_eq!(
            graph_task_href("acme", &graph, "project-1", "task-free").as_deref(),
            Some("/holdings/acme/projects-routines/projects/project-1/tasks")
        );
        assert_eq!(
            graph_actual_href("acme", &graph, "project-1", "actual-work").as_deref(),
            Some("/holdings/acme/projects-routines/projects/project-1/actuals")
        );
        assert_eq!(graph_actual_href("acme", &graph, "project-1", "actual-cost"), None);
        assert_eq!(graph_package_href("acme", &graph, "project-1", "missing"), None);
        assert_eq!(graph_task_href("acme", &graph, "project-1", "missing"), None);
        assert_eq!(graph_actual_href("acme", &graph, "project-1", "missing"), None);
        assert_eq!(graph_package_href("acme", &graph, "project-2", "milestone-1"), None);
        assert_eq!(graph_task_href("acme", &graph, "project-2", "task-9"), None);
        assert_eq!(graph_actual_href("acme", &graph, "project-2", "actual-work"), None);
        assert_eq!(graph_package_href("", &graph, "project-1", "milestone-1"), None);
        assert_eq!(graph_task_href("../x", &graph, "project-1", "task-9"), None);
    }

    #[test]
    fn structure_readbacks_confirm_only_recorded_assignments_and_links() {
        let graph = ProjectGraph {
            project: proj("active", 1),
            packages: vec![GraphPackage {
                milestone: mile("planned", 2),
                wbs: "1".to_owned(),
                depth: 0,
                tasks: Vec::new(),
                approved_minutes: 0,
                cost_by_currency: Vec::new(),
            }],
            tasks: vec![
                gtask("task-1", 2, Some("milestone-1"), Some(1)),
                gtask("task-2", 1, None, None),
            ],
            actuals: vec![
                GraphActual {
                    id: "project-package-actual-key-1".to_owned(),
                    milestone_id: "milestone-1".to_owned(),
                    source_kind: "work_log".to_owned(),
                    source_id: "log-1".to_owned(),
                    source_version: 2,
                    minutes: Some(480),
                    amount_minor: None,
                    currency: None,
                    user_id: Some("user-2".to_owned()),
                    current_source_version: 2,
                    source_state: "approved".to_owned(),
                    journal_status: None,
                    journal_id: None,
                },
                GraphActual {
                    id: "project-package-actual-key-2".to_owned(),
                    milestone_id: "milestone-1".to_owned(),
                    source_kind: "cost_allocation".to_owned(),
                    source_id: "alloc-1".to_owned(),
                    source_version: 1,
                    minutes: None,
                    amount_minor: Some(15000),
                    currency: Some("THB".to_owned()),
                    user_id: None,
                    current_source_version: 1,
                    source_state: "approved".to_owned(),
                    journal_status: Some("posted".to_owned()),
                    journal_id: Some("journal-1".to_owned()),
                },
            ],
            edges: Vec::new(),
            unassigned_tasks: Vec::new(),
            can_read_costs: true,
            is_project_owner: true,
            totals: crate::port::GraphTotals {
                approved_minutes: 480,
                cost_by_currency: vec![("THB".to_owned(), 15000)],
            },
        };
        let assigned = StructureReceipt {
            id: "project-1".to_owned(),
            version: 6,
            status: "active".to_owned(),
            task_id: Some("task-1".to_owned()),
            binding_version: Some(1),
            actual_id: None,
        };
        assert_eq!(
            assigned_task_readback_line(&assigned, "project-1", "milestone-1", &graph).as_deref(),
            Some("Recorded in the work breakdown: task task-1 is assigned to milestone-1.")
        );
        let mut stale_binding = assigned.clone();
        stale_binding.binding_version = Some(2);
        assert_eq!(
            assigned_task_readback_line(&stale_binding, "project-1", "milestone-1", &graph),
            None
        );
        let still_unassigned = StructureReceipt {
            task_id: Some("task-2".to_owned()),
            binding_version: Some(1),
            ..assigned.clone()
        };
        assert_eq!(
            assigned_task_readback_line(&still_unassigned, "project-1", "milestone-1", &graph),
            None
        );
        let mut foreign = assigned.clone();
        foreign.id = "project-2".to_owned();
        assert_eq!(
            assigned_task_readback_line(&foreign, "project-1", "milestone-1", &graph),
            None
        );
        let unassigned = StructureReceipt {
            task_id: Some("task-2".to_owned()),
            binding_version: Some(0),
            ..assigned.clone()
        };
        assert_eq!(
            unassigned_task_readback_line(&unassigned, "project-1", "milestone-1", &graph)
                .as_deref(),
            Some(
                "Recorded in the work breakdown: task task-2 is no longer assigned to milestone-1."
            )
        );
        assert_eq!(
            unassigned_task_readback_line(&assigned, "project-1", "milestone-1", &graph),
            None
        );
        let linked_log = StructureReceipt {
            task_id: None,
            binding_version: None,
            actual_id: Some("project-package-actual-key-1".to_owned()),
            ..assigned.clone()
        };
        assert_eq!(
            linked_actual_readback_line(
                &linked_log,
                "project-1",
                "milestone-1",
                "work_log",
                "log-1",
                2,
                &graph,
            )
            .as_deref(),
            Some("Recorded in the work breakdown: Work log log-1 is linked to milestone-1.")
        );
        let linked_cost = StructureReceipt {
            actual_id: Some("project-package-actual-key-2".to_owned()),
            ..linked_log.clone()
        };
        assert_eq!(
            linked_actual_readback_line(
                &linked_cost,
                "project-1",
                "milestone-1",
                "cost_allocation",
                "alloc-1",
                1,
                &graph,
            )
            .as_deref(),
            Some(
                "Recorded in the work breakdown: Cost allocation alloc-1 is linked to milestone-1."
            )
        );
        assert_eq!(
            linked_actual_readback_line(&linked_log, "project-1", "milestone-1", "work_log", "log-1", 1, &graph),
            None
        );
        assert_eq!(
            linked_actual_readback_line(&linked_log, "project-1", "milestone-2", "work_log", "log-1", 2, &graph),
            None
        );
        let mut moved_graph = graph.clone();
        moved_graph.actuals[0].source_state = "submitted".to_owned();
        assert_eq!(
            linked_actual_readback_line(&linked_log, "project-1", "milestone-1", "work_log", "log-1", 2, &moved_graph),
            None
        );
        moved_graph.actuals[0].source_state = "approved".to_owned();
        moved_graph.actuals[1].journal_status = Some("draft".to_owned());
        assert_eq!(
            linked_actual_readback_line(
                &linked_cost,
                "project-1",
                "milestone-1",
                "cost_allocation",
                "alloc-1",
                1,
                &moved_graph,
            ),
            None
        );
        let mut locked_graph = graph.clone();
        locked_graph.can_read_costs = false;
        assert_eq!(
            linked_actual_readback_line(
                &linked_cost,
                "project-1",
                "milestone-1",
                "cost_allocation",
                "alloc-1",
                1,
                &locked_graph,
            ),
            None
        );
        assert_eq!(
            linked_actual_readback_line(
                &linked_log,
                "project-1",
                "milestone-1",
                "work_log",
                "log-1",
                2,
                &locked_graph,
            )
            .as_deref(),
            Some("Recorded in the work breakdown: Work log log-1 is linked to milestone-1.")
        );
        let mut blank_cost_graph = graph.clone();
        blank_cost_graph.actuals[1].amount_minor = Some(0);
        assert_eq!(
            linked_actual_readback_line(
                &linked_cost,
                "project-1",
                "milestone-1",
                "cost_allocation",
                "alloc-1",
                1,
                &blank_cost_graph,
            ),
            None
        );
        blank_cost_graph.actuals[1].amount_minor = Some(15000);
        blank_cost_graph.actuals[1].currency = Some(String::new());
        assert_eq!(
            linked_actual_readback_line(
                &linked_cost,
                "project-1",
                "milestone-1",
                "cost_allocation",
                "alloc-1",
                1,
                &blank_cost_graph,
            ),
            None
        );
    }

    #[test]
    fn assign_option_draft_uses_graph_versions_and_rejects_foreign_package() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let package = mile("planned", 2);
        let option = TaskOption {
            id: "task-9".to_owned(),
            title: "Pour slab".to_owned(),
            state: "ready".to_owned(),
            version: 4,
            binding_version: 0,
        };
        let draft = assign_task_option_draft(
            "project-1",
            5,
            &package,
            &option,
            "Assign the prepared task.",
            &assign_task_key(nonce),
        )
        .expect("assign draft from option");
        assert_eq!(draft.task_id, "task-9");
        assert_eq!(draft.task_version, 4);
        assert_eq!(draft.binding_version, 0);
        assert_eq!(draft.milestone_id, "milestone-1");
        assert_eq!(draft.milestone_version, 2);
        assert_eq!(draft.expected_version, 5);
        let mut foreign = mile("planned", 2);
        foreign.project_id = "project-2".to_owned();
        assert_eq!(
            assign_task_option_draft(
                "project-1",
                5,
                &foreign,
                &option,
                "Assign the prepared task.",
                &assign_task_key(nonce),
            )
            .expect_err("cross-project assign option"),
            "Reload the work breakdown and try again."
        );
        let bound = TaskOption {
            binding_version: 3,
            version: 2,
            ..option.clone()
        };
        let removed = unassign_task_option_draft(
            "project-1",
            6,
            &package,
            &bound,
            "Remove the finished task.",
            &unassign_task_key(nonce),
        )
        .expect("unassign draft from option");
        assert_eq!(removed.task_version, 2);
        assert_eq!(removed.binding_version, 3);
        assert!(unassign_task_option_draft(
            "project-1",
            6,
            &package,
            &option,
            "Remove the finished task.",
            &unassign_task_key(nonce),
        )
        .is_err());
    }

    #[test]
    fn assign_draft_rejects_terminal_package() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let key = assign_task_key(nonce);
        for state in ["completed", "cancelled"] {
            let package = mile(state, 2);
            assert_eq!(
                assign_task_draft(
                    "project-1",
                    5,
                    &package,
                    "task-1",
                    "1",
                    "0",
                    "Bind task to milestone",
                    &key,
                )
                .expect_err("terminal assign"),
                "Reopen the milestone before assigning tasks to it."
            );
        }
        assert_eq!(
            assign_task_draft(
                "project-1",
                5,
                &mile("unknown", 2),
                "task-1",
                "1",
                "0",
                "Bind task to milestone",
                &key,
            )
            .expect_err("unknown-state assign"),
            "Reload the work breakdown and try again."
        );
        for state in ["planned", "in_progress"] {
            assert!(assignable_package(state));
            assert!(assign_task_draft(
                "project-1",
                5,
                &mile(state, 2),
                "task-1",
                "1",
                "0",
                "Bind task to milestone",
                &key,
            )
            .is_ok());
        }
        assert!(!assignable_package("completed"));
        assert!(!assignable_package("cancelled"));
        assert!(!assignable_package(""));
    }

    #[test]
    fn child_task_assign_draft_binds_new_task_under_selected_package() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let key = assign_task_key(nonce);
        let package = mile("planned", 2);
        let draft = child_task_assign_draft(
            "project-1",
            5,
            &package,
            "task-1",
            1,
            "Place the new task under this package.",
            &key,
        )
        .expect("child task assign draft");
        assert_eq!(draft.project_id, "project-1");
        assert_eq!(draft.expected_version, 5);
        assert_eq!(draft.task_id, "task-1");
        assert_eq!(draft.task_version, 1);
        assert_eq!(draft.milestone_id, package.id);
        assert_eq!(draft.milestone_version, 2);
        assert_eq!(draft.binding_version, 0);
        assert_eq!(draft.key, key);
        assert!(child_task_assign_draft(
            "project-1",
            5,
            &package,
            "task-1",
            0,
            "Place the new task under this package.",
            &key,
        )
        .is_err());
        assert_eq!(
            child_task_assign_draft(
                "project-1",
                5,
                &mile("completed", 2),
                "task-1",
                1,
                "Place the new task under this package.",
                &key,
            )
            .expect_err("terminal child parent"),
            "Reopen the milestone before assigning tasks to it."
        );
        let mut foreign = package.clone();
        foreign.project_id = "project-2".to_owned();
        assert_eq!(
            child_task_assign_draft(
                "project-1",
                5,
                &foreign,
                "task-1",
                1,
                "Place the new task under this package.",
                &key,
            )
            .expect_err("foreign child parent"),
            "Reload the work breakdown and try again."
        );
    }

    #[test]
    fn unassign_draft_rejects_terminal_package() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let key = unassign_task_key(nonce);
        for state in ["completed", "cancelled"] {
            let package = mile(state, 2);
            assert_eq!(
                unassign_task_draft(
                    "project-1",
                    5,
                    &package,
                    "task-1",
                    "1",
                    "1",
                    "Remove the finished task.",
                    &key,
                )
                .expect_err("terminal unassign"),
                "Reopen the milestone before removing tasks from it."
            );
        }
        assert_eq!(
            unassign_task_draft(
                "project-1",
                5,
                &mile("unknown", 2),
                "task-1",
                "1",
                "1",
                "Remove the finished task.",
                &key,
            )
            .expect_err("unknown-state unassign"),
            "Reload the work breakdown and try again."
        );
        let mut foreign = mile("planned", 2);
        foreign.project_id = "project-2".to_owned();
        assert_eq!(
            unassign_task_draft(
                "project-1",
                5,
                &foreign,
                "task-1",
                "1",
                "1",
                "Remove the finished task.",
                &key,
            )
            .expect_err("cross-project unassign"),
            "Reload the work breakdown and try again."
        );
        for state in ["planned", "in_progress"] {
            assert!(unassign_task_draft(
                "project-1",
                5,
                &mile(state, 2),
                "task-1",
                "1",
                "1",
                "Remove the finished task.",
                &key,
            )
            .is_ok());
        }
    }

    #[test]
    fn link_panel_visible_matches_owner_and_finance_paths() {
        assert!(link_panel_visible(Some(true), 0, true));
        assert!(link_panel_visible(Some(true), 2, true));
        assert!(link_panel_visible(None, 0, true));
        assert!(link_panel_visible(None, 0, false));
        assert!(link_panel_visible(Some(false), 1, true));
        assert!(link_panel_visible(Some(false), 0, false));
        assert!(!link_panel_visible(Some(false), 0, true));
    }

    fn mile(state: &str, version: i64) -> Milestone {
        Milestone {
            id: "milestone-1".to_owned(),
            project_id: "project-1".to_owned(),
            title: "Foundation".to_owned(),
            description: String::new(),
            state: state.to_owned(),
            version,
            due_at: 0,
            owner: "user-1".to_owned(),
            owner_user_id: "user-1".to_owned(),
            overdue: false,
            parent_milestone_id: None,
            ordinal_position: 0,
            depends_on_ids: Vec::new(),
            depends_on: Vec::new(),
            blocked_by: Vec::new(),
        }
    }

    #[test]
    fn project_frozen_blocks_every_non_active_state() {
        assert!(!project_frozen("active"));
        assert!(project_frozen("handoff_pending"));
        assert!(project_frozen("completed"));
        assert!(project_frozen("cancelled"));
        assert!(project_frozen(""));
    }

    #[test]
    fn milestone_actions_follow_state() {
        assert_eq!(
            milestone_actions("planned"),
            vec!["start", "complete", "cancel"]
        );
        assert_eq!(milestone_actions("in_progress"), vec!["complete", "cancel"]);
        assert_eq!(milestone_actions("completed"), vec!["reopen"]);
        assert!(milestone_actions("cancelled").is_empty());
        assert!(milestone_actions("unknown").is_empty());
        assert_eq!(action_label("reopen"), "Reopen");
    }

    #[test]
    fn milestone_actions_for_hides_blocked_start_and_complete() {
        let mut blocked = mile("planned", 1);
        blocked.depends_on = vec!["Foundation".to_owned()];
        blocked.blocked_by = vec!["Foundation".to_owned()];
        assert_eq!(milestone_actions_for(&blocked), vec!["cancel"]);
        blocked.state = "in_progress".to_owned();
        assert_eq!(milestone_actions_for(&blocked), vec!["cancel"]);
        blocked.state = "completed".to_owned();
        assert_eq!(milestone_actions_for(&blocked), vec!["reopen"]);
        assert_eq!(
            milestone_actions_for(&mile("planned", 1)),
            vec!["start", "complete", "cancel"]
        );
    }

    #[test]
    fn closure_draft_closes_child_before_parent_and_requires_tasks_closed() {
        let key = transition_key("0123456789abcdef0123456789abcdef", 2);
        let parent = mile("in_progress", 2);
        let mut open_child = mile("planned", 1);
        open_child.id = "milestone-2".to_owned();
        open_child.title = "Child".to_owned();
        open_child.parent_milestone_id = Some("milestone-1".to_owned());
        let mut done_child = open_child.clone();
        done_child.id = "milestone-3".to_owned();
        done_child.state = "completed".to_owned();
        let mut foreign_child = open_child.clone();
        foreign_child.id = "milestone-4".to_owned();
        foreign_child.parent_milestone_id = Some("milestone-9".to_owned());
        let milestones = vec![parent.clone(), open_child.clone(), done_child, foreign_child];
        assert_eq!(
            open_child_packages(&milestones, "milestone-1")
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<&str>>(),
            vec!["milestone-2"]
        );
        assert!(open_child_packages(&milestones, "").is_empty());
        assert_eq!(
            closure_draft("project-1", &parent, &milestones, &[], "All children finished", &key)
                .expect_err("open child blocks parent close"),
            "Complete or cancel the child work packages before closing this package."
        );
        let mut closed_child = open_child;
        closed_child.state = "cancelled".to_owned();
        let milestones = vec![parent.clone(), closed_child];
        let graph = ProjectGraph {
            project: proj("active", 1),
            packages: Vec::new(),
            tasks: vec![gtask("task-1", 4, Some("milestone-1"), Some(1))],
            actuals: Vec::new(),
            edges: Vec::new(),
            unassigned_tasks: Vec::new(),
            can_read_costs: false,
            is_project_owner: true,
            totals: crate::port::GraphTotals {
                approved_minutes: 0,
                cost_by_currency: Vec::new(),
            },
        };
        let open_task_rows = open_package_tasks(&graph, "milestone-1");
        assert_eq!(open_task_rows.len(), 1);
        assert_eq!(
            closure_draft(
                "project-1",
                &parent,
                &milestones,
                &open_task_rows,
                "All tasks finished",
                &key
            )
            .expect_err("open task blocks package close"),
            "Complete or cancel the assigned tasks before closing this package."
        );
        let draft = closure_draft(
            "project-1",
            &parent,
            &milestones,
            &[],
            "All children finished",
            &key,
        )
        .expect("closed children and tasks allow close");
        assert_eq!(draft.action, "complete");
        assert_eq!(draft.milestone_id, "milestone-1");
        assert_eq!(draft.expected_version, 2);
    }

    #[test]
    fn closure_wbs_readback_confirms_only_persisted_completed_package() {
        let receipt = TransitionReceipt {
            id: "milestone-1".to_owned(),
            version: 3,
            state: "completed".to_owned(),
        };
        let done = mile("completed", 3);
        let wbs = Wbs {
            project: proj("active", 2),
            milestones: vec![done],
        };
        assert_eq!(
            closure_wbs_readback_line(&receipt, &wbs).as_deref(),
            Some(
                "Package milestone-1 persisted as completed (version 3) in the reloaded work breakdown."
            )
        );
        let stale = TransitionReceipt {
            version: 2,
            ..receipt.clone()
        };
        assert_eq!(closure_wbs_readback_line(&stale, &wbs), None);
        let mut moved = wbs.clone();
        moved.milestones[0].state = "in_progress".to_owned();
        assert_eq!(closure_wbs_readback_line(&receipt, &moved), None);
        let mut foreign = wbs.clone();
        foreign.project.id = "project-2".to_owned();
        assert_eq!(closure_wbs_readback_line(&receipt, &foreign), None);
    }

    #[test]
    fn task_wbs_reload_line_confirms_only_bound_task_in_visible_wbs() {
        let mut detail = task_detail(&["complete"]);
        detail.task.state = "completed".to_owned();
        detail.task.version = 4;
        let receipt = ProjectTaskReceipt {
            id: "task-1".to_owned(),
            version: 4,
            state: "completed".to_owned(),
        };
        let mut graph = ProjectGraph {
            project: proj("active", 1),
            packages: Vec::new(),
            tasks: vec![gtask("task-1", 4, Some("milestone-1"), Some(1))],
            actuals: Vec::new(),
            edges: Vec::new(),
            unassigned_tasks: Vec::new(),
            can_read_costs: false,
            is_project_owner: true,
            totals: crate::port::GraphTotals {
                approved_minutes: 0,
                cost_by_currency: Vec::new(),
            },
        };
        graph.tasks[0].state = "completed".to_owned();
        let parent = mile("in_progress", 2);
        let wbs = Wbs {
            project: proj("active", 1),
            milestones: vec![parent],
        };
        assert_eq!(
            task_wbs_reload_line(&receipt, &detail, &graph, &wbs).as_deref(),
            Some(
                "Work breakdown reloaded for project-1: milestone milestone-1 present after task task-1 (version 4)."
            )
        );
        let mut missing = wbs.clone();
        missing.milestones.clear();
        assert_eq!(task_wbs_reload_line(&receipt, &detail, &graph, &missing), None);
        let mut foreign = wbs.clone();
        foreign.project.id = "project-2".to_owned();
        assert_eq!(
            task_wbs_reload_line(&receipt, &detail, &graph, &foreign),
            None
        );
        let mut stale_graph = graph.clone();
        stale_graph.tasks[0] = gtask("task-1", 3, Some("milestone-1"), Some(1));
        assert_eq!(
            task_wbs_reload_line(&receipt, &detail, &stale_graph, &wbs),
            None
        );
    }

    #[test]
    fn assigned_task_wbs_reload_line_confirms_only_bound_task_in_visible_wbs() {
        let receipt = StructureReceipt {
            id: "project-1".to_owned(),
            version: 6,
            status: "active".to_owned(),
            task_id: Some("task-1".to_owned()),
            binding_version: Some(1),
            actual_id: None,
        };
        let graph = ProjectGraph {
            project: proj("active", 1),
            packages: vec![GraphPackage {
                milestone: mile("in_progress", 2),
                wbs: "1".to_owned(),
                depth: 0,
                tasks: Vec::new(),
                approved_minutes: 0,
                cost_by_currency: Vec::new(),
            }],
            tasks: vec![gtask("task-1", 4, Some("milestone-1"), Some(1))],
            actuals: Vec::new(),
            edges: Vec::new(),
            unassigned_tasks: Vec::new(),
            can_read_costs: false,
            is_project_owner: true,
            totals: crate::port::GraphTotals {
                approved_minutes: 0,
                cost_by_currency: Vec::new(),
            },
        };
        let wbs = Wbs {
            project: proj("active", 1),
            milestones: vec![mile("in_progress", 2)],
        };
        assert_eq!(
            assigned_task_wbs_reload_line(&receipt, "project-1", "milestone-1", &graph, &wbs)
                .as_deref(),
            Some(
                "Work breakdown reloaded for project-1: milestone milestone-1 present after task task-1 assignment (binding version 1)."
            )
        );
        let mut foreign = wbs.clone();
        foreign.project.id = "project-2".to_owned();
        assert_eq!(
            assigned_task_wbs_reload_line(&receipt, "project-1", "milestone-1", &graph, &foreign),
            None
        );
        let mut stale = receipt.clone();
        stale.binding_version = Some(2);
        assert_eq!(
            assigned_task_wbs_reload_line(&stale, "project-1", "milestone-1", &graph, &wbs),
            None
        );
        let mut closed = wbs.clone();
        closed.milestones[0].state = "completed".to_owned();
        assert_eq!(
            assigned_task_wbs_reload_line(&receipt, "project-1", "milestone-1", &graph, &closed),
            None
        );
    }

    #[test]
    fn closure_dependency_reload_line_confirms_only_dependency_loaded_close() {
        let receipt = TransitionReceipt {
            id: "milestone-1".to_owned(),
            version: 3,
            state: "completed".to_owned(),
        };
        let done = mile("completed", 3);
        let mut dependent = mile("planned", 1);
        dependent.id = "milestone-2".to_owned();
        dependent.title = "Frame".to_owned();
        dependent.depends_on_ids = vec!["milestone-1".to_owned()];
        dependent.depends_on = vec!["Foundation".to_owned()];
        let page = MilestonePage {
            items: vec![done.clone(), dependent.clone()],
        };
        let wbs = Wbs {
            project: proj("active", 2),
            milestones: vec![done, dependent],
        };
        assert_eq!(
            closure_dependency_reload_line(&receipt, &page, &wbs).as_deref(),
            Some(
                "Dependencies reloaded for project-1: package milestone-1 completed (version 3) and no dependent remains blocked by it."
            )
        );
        let mut blocked_page = page.clone();
        blocked_page.items[1].blocked_by = vec!["Foundation".to_owned()];
        assert_eq!(
            closure_dependency_reload_line(&receipt, &blocked_page, &wbs),
            None
        );
        let mut stale_page = page.clone();
        stale_page.items[0].version = 2;
        assert_eq!(
            closure_dependency_reload_line(&receipt, &stale_page, &wbs),
            None
        );
        let mut foreign_page = page.clone();
        foreign_page.items[1].project_id = "project-2".to_owned();
        assert_eq!(
            closure_dependency_reload_line(&receipt, &foreign_page, &wbs),
            None
        );
    }

    #[test]
    fn record_link_of_accepts_exact_wbs_entry_as_structure() {
        let wbs_link = record_link_of("/holdings/acme/projects-routines/projects/project-1/wbs")
            .expect("exact wbs entry parses");
        assert_eq!(wbs_link.slug, "acme");
        assert_eq!(wbs_link.id, "project-1");
        assert_eq!(wbs_link.section, "structure");
        assert_eq!(
            record_link_of(
                "/holdings/acme/projects-routines/projects/project-1/wbs?recordSection=structure"
            )
            .map(|link| link.section),
            Some("structure")
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/projects-routines/projects/project-1/wbs?recordSection=tasks"
            ),
            None
        );
        assert_eq!(record_section_of("wbs"), None);
    }

    #[test]
    fn transition_draft_rejects_blocked_start_and_complete() {
        let key = transition_key("0123456789abcdef0123456789abcdef", 2);
        let mut blocked = mile("planned", 2);
        blocked.blocked_by = vec!["Foundation".to_owned()];
        assert_eq!(
            transition_draft("project-1", &blocked, "complete", "Work finished", &key)
                .expect_err("blocked complete"),
            "Complete the prerequisite milestones first."
        );
        assert_eq!(
            transition_draft("project-1", &blocked, "start", "Kick off", &key)
                .expect_err("blocked start"),
            "Complete the prerequisite milestones first."
        );
        assert!(transition_draft("project-1", &blocked, "cancel", "No longer needed", &key).is_ok());
    }

    fn hoff(status: &str, preparer: bool, recipient: bool, owner: bool) -> HandoffView {
        HandoffView {
            id: "handoff-1".to_owned(),
            project_id: "project-1".to_owned(),
            source_project_version: 5,
            recipient_id: "user-2".to_owned(),
            status: status.to_owned(),
            version: 1,
            snapshot_sha256: "a".repeat(64),
            evidence: "Evidence retained".to_owned(),
            prepared_by: "user-1".to_owned(),
            prepared_at: 1,
            decided_by: String::new(),
            decided_at: None,
            decision_reason: String::new(),
            approved_minutes: 0,
            can_read_costs: false,
            is_project_owner: owner,
            is_recipient: recipient,
            is_preparer: preparer,
        }
    }

    #[test]
    fn handoff_actions_split_preparer_and_recipient_sides() {
        assert_eq!(
            handoff_actions(&hoff("pending", true, false, true), Some("handoff_pending")),
            vec!["cancel-handoff"]
        );
        assert_eq!(
            handoff_actions(
                &hoff("pending", false, true, false),
                Some("handoff_pending")
            ),
            vec!["accept-handoff", "reject-handoff"]
        );
        assert_eq!(
            handoff_actions(&hoff("accepted", false, true, false), Some("completed")),
            vec!["reopen"]
        );
        assert!(
            handoff_actions(&hoff("pending", false, false, false), Some("handoff_pending"))
                .is_empty()
        );
        assert!(handoff_actions(&hoff("accepted", false, true, false), Some("active")).is_empty());
        assert!(
            handoff_actions(&hoff("accepted", true, false, true), Some("completed")).is_empty()
        );
        assert!(
            handoff_actions(&hoff("cancelled", true, false, true), Some("handoff_pending"))
                .is_empty()
        );
        assert!(
            handoff_actions(&hoff("cancelled", false, true, false), Some("completed")).is_empty()
        );
    }

    #[test]
    fn handoff_recipient_options_exclude_project_owner() {
        let members = vec![
            "user-1".to_owned(),
            "user-2".to_owned(),
            "user-2".to_owned(),
            String::new(),
        ];
        assert_eq!(
            handoff_recipient_options(Some("user-1"), &members),
            vec!["user-2".to_owned()]
        );
        assert_eq!(
            handoff_recipient_options(None, &members),
            vec!["user-1".to_owned(), "user-2".to_owned()]
        );
    }

    #[test]
    fn handoff_decide_readback_line_confirms_only_the_recorded_decision() {
        let make_draft = |action: &str, expected_version: i64, handoff_version: i64| DecideHandoff {
            project_id: "project-1".to_owned(),
            handoff_id: "handoff-1".to_owned(),
            handoff_version,
            expected_version,
            action: action.to_owned(),
            reason: "Accepted after review.".to_owned(),
            key: "key-1234".to_owned(),
        };
        let make_receipt = |state: &str, version: i64| crate::port::HandoffReceipt {
            id: "project-1".to_owned(),
            version,
            state: state.to_owned(),
            handoff_id: "handoff-1".to_owned(),
            snapshot_sha256: "a".repeat(64),
        };
        let decided = |status: &str, decider: &str| {
            let mut row = hoff("pending", false, true, false);
            row.status = status.to_owned();
            row.version = 2;
            row.decided_by = decider.to_owned();
            row.decided_at = Some(2);
            row.decision_reason = "Accepted after review.".to_owned();
            row
        };
        let before = hoff("pending", false, true, false);
        let accept = make_draft("accept-handoff", 6, 1);
        let accept_receipt = make_receipt("completed", 7);
        let accepted = decided("accepted", "user-2");
        let completed = proj("completed", 7);
        assert_eq!(
            handoff_decide_readback_line("project-1", &before, &accept, &accept_receipt, &accepted, Some(&completed)),
            Some(
                "Recorded handoff decision for project project-1: handoff handoff-1 is accepted, project is completed (version 7)."
                    .to_owned()
            )
        );
        let reject = make_draft("reject-handoff", 6, 1);
        let reject_receipt = make_receipt("active", 7);
        let rejected = decided("rejected", "user-2");
        let active = proj("active", 7);
        assert_eq!(
            handoff_decide_readback_line("project-1", &before, &reject, &reject_receipt, &rejected, Some(&active)),
            Some(
                "Recorded handoff decision for project project-1: handoff handoff-1 is rejected, project is active (version 7)."
                    .to_owned()
            )
        );
        let preparer_before = hoff("pending", true, false, true);
        let cancel = make_draft("cancel-handoff", 6, 1);
        let cancelled = decided("cancelled", "user-1");
        assert_eq!(
            handoff_decide_readback_line("project-1", &preparer_before, &cancel, &reject_receipt, &cancelled, Some(&active)),
            Some(
                "Recorded handoff decision for project project-1: handoff handoff-1 is cancelled, project is active (version 7)."
                    .to_owned()
            )
        );
        let mut reopen_before = hoff("accepted", false, true, false);
        reopen_before.decided_by = "user-2".to_owned();
        reopen_before.decided_at = Some(2);
        reopen_before.decision_reason = "Accepted after review.".to_owned();
        let reopen = make_draft("reopen", 7, 1);
        let reopen_receipt = make_receipt("active", 8);
        let reopened_project = proj("active", 8);
        assert_eq!(
            handoff_decide_readback_line(
                "project-1",
                &reopen_before,
                &reopen,
                &reopen_receipt,
                &reopen_before,
                Some(&reopened_project)
            ),
            Some(
                "Recorded handoff decision for project project-1: handoff handoff-1 is accepted, project is active (version 8)."
                    .to_owned()
            )
        );
        let mut stale = accepted.clone();
        stale.version = 1;
        let mut moved = accepted.clone();
        moved.status = "rejected".to_owned();
        let mut foreign = accepted.clone();
        foreign.id = "handoff-2".to_owned();
        let mut foreign_project = accepted.clone();
        foreign_project.project_id = "project-2".to_owned();
        let mut changed_snapshot = accepted.clone();
        changed_snapshot.snapshot_sha256 = "b".repeat(64);
        let mut changed_recipient = accepted.clone();
        changed_recipient.recipient_id = "user-3".to_owned();
        let mut self_decided = accepted.clone();
        self_decided.decided_by = "user-1".to_owned();
        let mut undecided_at = accepted.clone();
        undecided_at.decided_at = None;
        let mut changed_reason = accepted.clone();
        changed_reason.decision_reason = "Other reason.".to_owned();
        let stale_receipt = make_receipt("completed", 6);
        let moved_receipt = make_receipt("active", 7);
        let stale_project = proj("completed", 6);
        let moved_project = proj("active", 7);
        let mut already_decided = before.clone();
        already_decided.status = "accepted".to_owned();
        let wrong_cancel = decided("cancelled", "user-2");
        let mut reopen_bumped = reopen_before.clone();
        reopen_bumped.version = 2;
        let mut reopen_changed = reopen_before.clone();
        reopen_changed.decision_reason = "Changed reason.".to_owned();
        for found in [&stale, &moved, &foreign, &foreign_project, &changed_snapshot, &changed_recipient, &self_decided, &undecided_at, &changed_reason] {
            assert_eq!(
                handoff_decide_readback_line("project-1", &before, &accept, &accept_receipt, found, Some(&completed)),
                None
            );
        }
        assert_eq!(
            handoff_decide_readback_line("project-1", &before, &accept, &stale_receipt, &accepted, Some(&completed)),
            None
        );
        assert_eq!(
            handoff_decide_readback_line("project-1", &before, &accept, &moved_receipt, &accepted, Some(&completed)),
            None
        );
        assert_eq!(
            handoff_decide_readback_line("project-1", &before, &accept, &accept_receipt, &accepted, None),
            None
        );
        assert_eq!(
            handoff_decide_readback_line("project-1", &before, &accept, &accept_receipt, &accepted, Some(&stale_project)),
            None
        );
        assert_eq!(
            handoff_decide_readback_line("project-1", &before, &accept, &accept_receipt, &accepted, Some(&moved_project)),
            None
        );
        assert_eq!(
            handoff_decide_readback_line("project-1", &already_decided, &accept, &accept_receipt, &accepted, Some(&completed)),
            None
        );
        assert_eq!(
            handoff_decide_readback_line("project-1", &preparer_before, &cancel, &reject_receipt, &wrong_cancel, Some(&active)),
            None
        );
        assert_eq!(
            handoff_decide_readback_line("project-1", &reopen_before, &reopen, &reopen_receipt, &reopen_bumped, Some(&reopened_project)),
            None
        );
        assert_eq!(
            handoff_decide_readback_line("project-1", &reopen_before, &reopen, &reopen_receipt, &reopen_changed, Some(&reopened_project)),
            None
        );
    }

    #[test]
    fn handoff_prepare_readback_line_confirms_only_the_recorded_preparation() {
        let draft = PrepareHandoff {
            project_id: "project-1".to_owned(),
            expected_version: 5,
            recipient_id: "user-2".to_owned(),
            evidence: "Evidence retained".to_owned(),
            reason: "Send for independent acceptance.".to_owned(),
            key: "proj-handoff-nonce-1".to_owned(),
        };
        let receipt = crate::port::HandoffReceipt {
            id: "project-1".to_owned(),
            version: 6,
            state: "handoff_pending".to_owned(),
            handoff_id: "project-handoff-proj-handoff-nonce-1".to_owned(),
            snapshot_sha256: "a".repeat(64),
        };
        let mut found = hoff("pending", true, false, true);
        found.id = "project-handoff-proj-handoff-nonce-1".to_owned();
        let pending_project = proj("handoff_pending", 6);
        let want = Some(
            "Recorded handoff preparation for project project-1: handoff project-handoff-proj-handoff-nonce-1 is pending for user-2, project is handoff_pending (version 6)."
                .to_owned(),
        );
        assert_eq!(
            handoff_prepare_readback_line("project-1", Some("user-1"), &draft, &receipt, &found, Some(&pending_project)),
            want
        );
        let mut padded = draft.clone();
        padded.evidence = "  Evidence retained  ".to_owned();
        assert_eq!(
            handoff_prepare_readback_line("project-1", Some("user-1"), &padded, &receipt, &found, Some(&pending_project)),
            want
        );
        let mut stale_version = found.clone();
        stale_version.version = 2;
        let mut moved_status = found.clone();
        moved_status.status = "accepted".to_owned();
        let mut foreign = found.clone();
        foreign.id = "project-handoff-other".to_owned();
        let mut foreign_project = found.clone();
        foreign_project.project_id = "project-2".to_owned();
        let mut changed_snapshot = found.clone();
        changed_snapshot.snapshot_sha256 = "b".repeat(64);
        let mut changed_recipient = found.clone();
        changed_recipient.recipient_id = "user-3".to_owned();
        let mut self_recipient = found.clone();
        self_recipient.recipient_id = "user-1".to_owned();
        let mut wrong_preparer = found.clone();
        wrong_preparer.prepared_by = "user-9".to_owned();
        let mut unstamped = found.clone();
        unstamped.prepared_at = 0;
        let mut changed_evidence = found.clone();
        changed_evidence.evidence = "Other evidence.".to_owned();
        let mut stale_source = found.clone();
        stale_source.source_project_version = 4;
        let mut already_decided = found.clone();
        already_decided.status = "accepted".to_owned();
        already_decided.version = 2;
        already_decided.decided_by = "user-2".to_owned();
        already_decided.decided_at = Some(2);
        already_decided.decision_reason = "Accepted after review.".to_owned();
        for row in [&stale_version, &moved_status, &foreign, &foreign_project, &changed_snapshot, &changed_recipient, &self_recipient, &wrong_preparer, &unstamped, &changed_evidence, &stale_source, &already_decided] {
            assert_eq!(
                handoff_prepare_readback_line("project-1", Some("user-1"), &draft, &receipt, row, Some(&pending_project)),
                None
            );
        }
        let mut stale_receipt = receipt.clone();
        stale_receipt.version = 5;
        let mut moved_receipt = receipt.clone();
        moved_receipt.state = "active".to_owned();
        let mut foreign_receipt = receipt.clone();
        foreign_receipt.handoff_id = "project-handoff-other".to_owned();
        let stale_project = proj("handoff_pending", 5);
        let moved_project = proj("active", 6);
        let mut foreign_owner_project = pending_project.clone();
        foreign_owner_project.owner = "user-9".to_owned();
        let mut owner_recipient = draft.clone();
        owner_recipient.recipient_id = "user-1".to_owned();
        assert_eq!(
            handoff_prepare_readback_line("project-1", Some("user-1"), &draft, &stale_receipt, &found, Some(&pending_project)),
            None
        );
        assert_eq!(
            handoff_prepare_readback_line("project-1", Some("user-1"), &draft, &moved_receipt, &found, Some(&pending_project)),
            None
        );
        assert_eq!(
            handoff_prepare_readback_line("project-1", Some("user-1"), &draft, &foreign_receipt, &found, Some(&pending_project)),
            None
        );
        assert_eq!(
            handoff_prepare_readback_line("project-1", None, &draft, &receipt, &found, Some(&pending_project)),
            None
        );
        assert_eq!(
            handoff_prepare_readback_line("project-1", Some("user-9"), &draft, &receipt, &found, Some(&pending_project)),
            None
        );
        assert_eq!(
            handoff_prepare_readback_line("project-1", Some("user-1"), &owner_recipient, &receipt, &found, Some(&pending_project)),
            None
        );
        assert_eq!(
            handoff_prepare_readback_line("project-1", Some("user-1"), &draft, &receipt, &found, None),
            None
        );
        assert_eq!(
            handoff_prepare_readback_line("project-1", Some("user-1"), &draft, &receipt, &found, Some(&stale_project)),
            None
        );
        assert_eq!(
            handoff_prepare_readback_line("project-1", Some("user-1"), &draft, &receipt, &found, Some(&moved_project)),
            None
        );
        assert_eq!(
            handoff_prepare_readback_line("project-1", Some("user-1"), &draft, &receipt, &found, Some(&foreign_owner_project)),
            None
        );
    }

    fn proj(state: &str, version: i64) -> Project {
        Project {
            id: "project-1".to_owned(),
            title: "Alpha".to_owned(),
            description: String::new(),
            owner: "user-1".to_owned(),
            state: state.to_owned(),
            version,
            updated_at: 1,
        }
    }

    fn aset(state: &str, version: i64) -> AttachmentSet {
        AttachmentSet {
            id: "set-1".to_owned(),
            target_type: "project".to_owned(),
            target_id: "project-1".to_owned(),
            component_kind: "record".to_owned(),
            component_ref: None,
            purpose_key: "handoff".to_owned(),
            expected_target_version: version,
            policy_version: 3,
            classification: "internal".to_owned(),
            required_count: 1,
            max_files: 10,
            state: state.to_owned(),
            created_at: 1,
            updated_at: 1,
            links: Vec::new(),
        }
    }

    #[test]
    fn set_project_ready_requires_active_exact_version_draft() {
        assert!(set_project_ready(&aset("draft", 4), &proj("active", 4)));
        assert!(!set_project_ready(&aset("draft", 4), &proj("active", 5)));
        assert!(!set_project_ready(&aset("draft", 4), &proj("completed", 4)));
        assert!(!set_project_ready(&aset("bound", 4), &proj("active", 4)));
        assert!(!set_project_ready(&aset("draft", 0), &proj("active", 0)));
    }

    fn alink(id: &str, state: &str) -> AttachmentLink {
        AttachmentLink {
            id: id.to_owned(),
            source_id: Some("source-1".to_owned()),
            filename: "scan.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: Some(4),
            source_state: Some("available".to_owned()),
            link_state: state.to_owned(),
            caption: None,
            preview_available: true,
            created_at: 1,
            expires_at: 9,
            bound_at: Some(2),
        }
    }

    fn lstat() -> AttachmentLinkStatus {
        AttachmentLinkStatus {
            link_id: "link-1".to_owned(),
            set_id: "set-1".to_owned(),
            source_id: Some("source-1".to_owned()),
            source_state: Some("available".to_owned()),
            link_state: "bound".to_owned(),
            scan_attempts: 2,
            scan_last_result: Some("clean".to_owned()),
            scan_last_error: None,
            scan_signature: Some("sig-1".to_owned()),
            scan_definition_updated_at: Some(3),
            scan_scanned_at: Some(4),
            preview_available: true,
            bindable: false,
            expires_at: 9,
            bound_at: Some(2),
            withdrawn_at: None,
        }
    }

    #[test]
    fn link_status_openable_and_hints_follow_server_content_gates() {
        let ready = lstat();
        assert!(link_status_openable(&ready));
        assert_eq!(link_open_hint(&ready), "Ready to open.");
        let row = link_status_row(&ready);
        assert_eq!(row.id, "link-1");
        assert_eq!(row.title, "bound");
        assert!(row.sub.contains("available"), "{row:?}");
        assert!(row.sub.contains("Preview ready"), "{row:?}");
        let mut withdrawn = lstat();
        withdrawn.link_state = "withdrawn".to_owned();
        withdrawn.withdrawn_at = Some(5);
        assert!(!link_status_openable(&withdrawn));
        assert_eq!(
            link_open_hint(&withdrawn),
            "This file is no longer available."
        );
        let mut expired = lstat();
        expired.link_state = "expired".to_owned();
        assert!(!link_status_openable(&expired));
        assert_eq!(
            link_open_hint(&expired),
            "This file is no longer available."
        );
        let mut quarantined = lstat();
        quarantined.source_state = Some("quarantined".to_owned());
        assert!(!link_status_openable(&quarantined));
        assert_eq!(
            link_open_hint(&quarantined),
            "The file is still being checked or was rejected."
        );
        let mut unscanned = lstat();
        unscanned.scan_scanned_at = None;
        unscanned.scan_definition_updated_at = None;
        assert!(!link_status_openable(&unscanned));
        assert_eq!(
            link_open_hint(&unscanned),
            "The file has not finished its safety check."
        );
        let mut sourceless = lstat();
        sourceless.source_id = None;
        sourceless.source_state = None;
        assert!(!link_status_openable(&sourceless));
    }

    #[test]
    fn attachment_content_href_escapes_and_rejects_bad_variant() {
        assert_eq!(
            attachment_content_href("acme", "project-1", "link-1", "original").as_deref(),
            Some(
                "/api/v1/holdings/acme/projects/project-1/attachment-links/link-1/content?variant=original"
            )
        );
        assert_eq!(
            attachment_content_href("acme", "project-1", "link-1", "preview").as_deref(),
            Some(
                "/api/v1/holdings/acme/projects/project-1/attachment-links/link-1/content?variant=preview"
            )
        );
        assert_eq!(
            attachment_content_href("a/b c", "project-1", "x/y", "preview"),
            None
        );
        assert_eq!(
            attachment_content_href("acme", "project-1", "link-1", "other"),
            None
        );
        assert_eq!(
            attachment_content_href("", "project-1", "link-1", "original"),
            None
        );
        assert_eq!(
            attachment_content_href("acme", "", "link-1", "original"),
            None
        );
        assert!(
            attachment_content_href("a b", "project-1", "link-1", "preview")
                .is_some_and(|href| href.contains("a%20b"))
        );
    }

    #[test]
    fn attachments_visible_requires_matching_record_and_scoped_sets() {
        let list = Ok(AttachmentSetPage {
            items: vec![aset("staged", 2)],
        });
        let record = Ok(Some(proj("active", 2)));
        assert!(attachments_visible("project-1", Some(&record), Some(&list)));
        let other_record = Ok(Some(Project {
            id: "project-2".to_owned(),
            ..proj("active", 2)
        }));
        assert!(!attachments_visible(
            "project-1",
            Some(&other_record),
            Some(&list)
        ));
        let missing_record: Result<Option<Project>, ProjectsError> = Ok(None);
        assert!(!attachments_visible(
            "project-1",
            Some(&missing_record),
            Some(&list)
        ));
        let mut foreign = aset("staged", 2);
        foreign.target_id = "project-2".to_owned();
        let foreign_list = Ok(AttachmentSetPage {
            items: vec![foreign],
        });
        assert!(!attachments_visible(
            "project-1",
            Some(&record),
            Some(&foreign_list)
        ));
        assert!(!attachments_visible("", Some(&record), Some(&list)));
        assert!(!attachments_visible("project-1", None, Some(&list)));
        assert!(!attachments_visible("project-1", Some(&record), None));
    }

    #[test]
    fn link_download_ready_requires_set_link_and_fresh_link_state() {
        let link = alink("link-1", "bound");
        let status = lstat();
        assert!(link_download_ready(&link, &status, "set-1"));
        assert!(!link_download_ready(&link, &status, "set-2"));
        let other_link = alink("link-2", "bound");
        assert!(!link_download_ready(&other_link, &status, "set-1"));
        let withdrawn_link = alink("link-1", "withdrawn");
        assert!(!link_download_ready(&withdrawn_link, &status, "set-1"));
        let expired_link = alink("link-1", "expired");
        assert!(!link_download_ready(&expired_link, &status, "set-1"));
        let mut wrong_set = lstat();
        wrong_set.set_id = "set-2".to_owned();
        assert!(!link_download_ready(&link, &wrong_set, "set-1"));
    }

    fn supersede_page() -> (AttachmentSet, AttachmentSet) {
        let mut old = aset("bound", 3);
        old.id = "set-old".to_owned();
        old.links = vec![
            alink("link-old", "bound"),
            alink("link-draft", "draft"),
            alink("link-gone", "withdrawn"),
        ];
        (aset("draft", 4), old)
    }

    #[test]
    fn supersede_options_only_bound_same_project_and_purpose() {
        let (draft, old) = supersede_page();
        let mut other_purpose = aset("bound", 3);
        other_purpose.id = "set-other".to_owned();
        other_purpose.purpose_key = "deliverable".to_owned();
        other_purpose.links = vec![alink("link-other", "bound")];
        let mut other_project = aset("bound", 3);
        other_project.id = "set-far".to_owned();
        other_project.target_id = "project-2".to_owned();
        other_project.links = vec![alink("link-far", "bound")];
        let mut own_draft = aset("draft", 3);
        own_draft.id = "set-own".to_owned();
        own_draft.links = vec![alink("link-own", "bound")];
        let page = AttachmentSetPage {
            items: vec![old.clone(), other_purpose, other_project, own_draft],
        };
        let options = supersede_options(&page, &draft);
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].link.id, "link-old");
        assert_eq!(options[0].set.id, "set-old");
        assert!(find_supersede_option(&options, "link-old").is_some());
        assert!(find_supersede_option(&options, "link-draft").is_none());
        let row = supersede_option_row(&options[0]);
        assert_eq!(row.id, "link-old");
        assert_eq!(row.title, "scan.pdf");
        assert!(row.sub.contains("Handoff"));
    }

    #[test]
    fn reserve_supersede_draft_builds_and_rejects_locally() {
        let (draft, old) = supersede_page();
        let file = UploadFile {
            name: "scan.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: Arc::new(vec![1, 2, 3, 4]),
        };
        let key = reserve_file_key("0123456789abcdef0123456789abcdef");
        let link = find_supersede_option(
            &supersede_options(
                &AttachmentSetPage {
                    items: vec![old.clone()],
                },
                &draft,
            ),
            "link-old",
        )
        .expect("candidate")
        .link
        .clone();
        let made = reserve_supersede_draft(&draft, &file, " Corrected scan ", &old, &link, &key)
            .expect("supersede draft");
        assert_eq!(made.set_id, "set-1");
        assert_eq!(made.supersedes_link_id.as_deref(), Some("link-old"));
        assert_eq!(made.caption.as_deref(), Some("Corrected scan"));
        assert_eq!(made.key, key);
        let plain = reserve_file_draft(&draft, &file, "", &key).expect("plain draft");
        assert_eq!(plain.supersedes_link_id, None);
        let reject = "Choose a bound file from this project and purpose to replace.";
        assert_eq!(
            reserve_supersede_draft(&draft, &file, "", &old, &alink("link-draft", "draft"), &key)
                .expect_err("draft link"),
            reject
        );
        let mut not_bound = old.clone();
        not_bound.state = "draft".to_owned();
        assert_eq!(
            reserve_supersede_draft(&draft, &file, "", &not_bound, &link, &key)
                .expect_err("draft set"),
            reject
        );
        let mut wrong_purpose = old.clone();
        wrong_purpose.purpose_key = "deliverable".to_owned();
        assert_eq!(
            reserve_supersede_draft(&draft, &file, "", &wrong_purpose, &link, &key)
                .expect_err("wrong purpose"),
            reject
        );
        let mut wrong_target = old.clone();
        wrong_target.target_id = "project-2".to_owned();
        assert_eq!(
            reserve_supersede_draft(&draft, &file, "", &wrong_target, &link, &key)
                .expect_err("wrong target"),
            reject
        );
        assert_eq!(
            reserve_supersede_draft(
                &draft,
                &file,
                "",
                &old,
                &alink("link-missing", "bound"),
                &key
            )
            .expect_err("link outside set"),
            reject
        );
        assert_eq!(
            reserve_supersede_draft(&aset("bound", 4), &file, "", &old, &link, &key)
                .expect_err("bound staging set"),
            "Reload the attachment sets and try again."
        );
    }

    #[test]
    fn create_set_draft_requires_active_project() {
        let key = create_set_key("0123456789abcdef0123456789abcdef");
        assert!(create_set_draft(&proj("active", 2), "handoff", "", &key).is_ok());
        assert_eq!(
            create_set_draft(&proj("completed", 2), "handoff", "", &key)
                .expect_err("frozen project"),
            "Reload the project and try again."
        );
    }

    #[test]
    fn transition_draft_builds_or_rejects_locally() {
        let key = transition_key("0123456789abcdef0123456789abcdef", 2);
        assert_eq!(key, "mile-trans-0123456789abcdef0123456789abcdef-v2");
        assert!((8..=180).contains(&key.len()));
        let draft = transition_draft(
            "project-1",
            &mile("planned", 2),
            "start",
            " Kick off ",
            &key,
        )
        .expect("draft");
        assert_eq!(draft.milestone_id, "milestone-1");
        assert_eq!(draft.expected_version, 2);
        assert_eq!(draft.key, key);
        assert_eq!(
            transition_draft(
                "project-1",
                &mile("completed", 2),
                "start",
                "Kick off",
                &key
            )
            .expect_err("start from completed"),
            "Choose an action available for this milestone state."
        );
        assert_eq!(
            transition_draft("project-1", &mile("planned", 2), "start", " x ", &key)
                .expect_err("short reason"),
            "Enter a reason of 3 to 2000 characters."
        );
        assert_eq!(
            transition_draft("project-1", &mile("planned", 0), "start", "Kick off", &key)
                .expect_err("bad version"),
            "Reload the milestone and try again."
        );
        assert_eq!(
            transition_draft("", &mile("planned", 2), "start", "Kick off", &key)
                .expect_err("missing project"),
            "Reload the milestone and try again."
        );
    }

    #[test]
    fn due_iso_builds_midnight_z_or_rejects() {
        assert_eq!(
            due_iso("2028-02-29"),
            Some("2028-02-29T00:00:00Z".to_owned())
        );
        assert_eq!(due_iso("2026-02-29"), None);
        assert_eq!(due_iso("2026-04-31"), None);
        assert_eq!(due_iso("2026-13-01"), None);
        assert_eq!(due_iso("2026-1-01"), None);
        assert_eq!(due_iso("0000-01-01"), None);
        assert_eq!(due_iso(""), None);
        assert_eq!(due_iso("2026-03-01T00:00:00Z"), None);
    }

    #[test]
    fn create_key_and_owner_options() {
        assert_eq!(
            create_key("0123456789abcdef0123456789abcdef"),
            "mile-new-0123456789abcdef0123456789abcdef"
        );
        assert_eq!(
            owner_options(
                Some("user-1"),
                &["user-2".to_owned(), "user-1".to_owned(), "".to_owned()]
            ),
            vec!["user-1".to_owned(), "user-2".to_owned()]
        );
        assert!(owner_options(None, &[]).is_empty());
    }

    #[test]
    fn create_draft_builds_or_rejects_locally() {
        let key = create_key("0123456789abcdef0123456789abcdef");
        let draft = create_draft(
            "project-1",
            " Pour slab ",
            " Ground floor ",
            "2026-03-01",
            "user-2",
            " Scope confirmed ",
            &key,
        )
        .expect("draft");
        assert_eq!(draft.due_at, "2026-03-01T00:00:00Z");
        assert_eq!(draft.owner_user_id, "user-2");
        assert_eq!(draft.key, key);
        assert_eq!(
            create_draft(
                "project-1",
                " x ",
                "",
                "2026-03-01",
                "user-2",
                "Scope confirmed",
                &key
            )
            .expect_err("short title"),
            "Enter a title of 2 to 200 characters."
        );
        assert_eq!(
            create_draft(
                "project-1",
                "Pour slab",
                "",
                "2026-02-30",
                "user-2",
                "Scope confirmed",
                &key
            )
            .expect_err("bad date"),
            "Enter a valid due date."
        );
        assert_eq!(
            create_draft(
                "project-1",
                "Pour slab",
                "",
                "2026-03-01",
                "",
                "Scope confirmed",
                &key
            )
            .expect_err("missing owner"),
            "Choose a milestone owner from the project members."
        );
        assert_eq!(
            create_draft(
                "project-1",
                "Pour slab",
                "",
                "2026-03-01",
                "user-2",
                " x ",
                &key
            )
            .expect_err("short reason"),
            "Enter a reason of 3 to 2000 characters."
        );
        assert_eq!(
            create_draft(
                "",
                "Pour slab",
                "",
                "2026-03-01",
                "user-2",
                "Scope confirmed",
                &key
            )
            .expect_err("missing project"),
            "Reload the project and try again."
        );
    }

    #[test]
    fn revise_key_options_and_due_preservation() {
        assert_eq!(
            revise_key("0123456789abcdef0123456789abcdef", 2),
            "mile-revise-0123456789abcdef0123456789abcdef-v2"
        );
        assert_eq!(
            revise_options(
                Some("user-1"),
                &["user-2".to_owned(), "user-1".to_owned()],
                "user-3",
            ),
            vec![
                "user-3".to_owned(),
                "user-1".to_owned(),
                "user-2".to_owned()
            ]
        );
        assert_eq!(revise_options(None, &[], ""), Vec::<String>::new());
        assert_eq!(
            due_iso_at(1_772_343_000_500),
            Some("2026-03-01T05:30:00.500Z".to_owned())
        );
        assert_eq!(due_iso_at(0), None);
        assert_eq!(
            revise_due_at(1_772_343_000_500, "2026-03-01", "2026-03-01"),
            Some("2026-03-01T05:30:00.500Z".to_owned())
        );
        assert_eq!(
            revise_due_at(1_772_343_000_500, "2026-03-01", "2026-03-02"),
            Some("2026-03-02T00:00:00Z".to_owned())
        );
        assert_eq!(revise_due_at(0, "", ""), None);
    }

    #[test]
    fn revise_draft_reassigns_and_rejects_terminal_and_bad_input() {
        let key = revise_key("0123456789abcdef0123456789abcdef", 2);
        let mut current = mile("in_progress", 2);
        current.due_at = 1_772_343_000_500;
        let draft = revise_draft(
            "project-1",
            &current,
            " Pour slab ",
            " Ground floor ",
            "2026-03-01",
            "user-2",
            " Reassigned to Ana ",
            &key,
        )
        .expect("draft");
        assert_eq!(draft.milestone_id, "milestone-1");
        assert_eq!(draft.owner_user_id, "user-2");
        assert_eq!(draft.expected_version, 2);
        assert_eq!(draft.due_at, "2026-03-01T05:30:00.500Z");
        assert_eq!(draft.key, key);
        let moved = revise_draft(
            "project-1",
            &current,
            "Pour slab",
            "",
            "2026-03-05",
            "user-1",
            "Date moved",
            &key,
        )
        .expect("moved draft");
        assert_eq!(moved.due_at, "2026-03-05T00:00:00Z");
        assert_eq!(
            revise_draft(
                "project-1",
                &mile("completed", 2),
                "Pour slab",
                "",
                "2026-03-01",
                "user-2",
                "Scope confirmed",
                &key,
            )
            .expect_err("terminal must fail"),
            "Reopen the milestone before editing its details."
        );
        assert_eq!(
            revise_draft(
                "project-1",
                &mile("cancelled", 2),
                "Pour slab",
                "",
                "2026-03-01",
                "user-2",
                "Scope confirmed",
                &key,
            )
            .expect_err("cancelled must fail"),
            "Reopen the milestone before editing its details."
        );
        assert_eq!(
            revise_draft(
                "project-1",
                &current,
                "Pour slab",
                "",
                "2026-02-30",
                "user-2",
                "Scope confirmed",
                &key,
            )
            .expect_err("bad date"),
            "Enter a valid due date."
        );
        assert_eq!(
            revise_draft(
                "project-1",
                &current,
                "Pour slab",
                "",
                "2026-03-01",
                "",
                "Scope confirmed",
                &key,
            )
            .expect_err("missing owner"),
            "Choose a milestone owner from the project members."
        );
        assert_eq!(
            revise_draft(
                "",
                &current,
                "Pour slab",
                "",
                "2026-03-01",
                "user-2",
                "Scope confirmed",
                &key,
            )
            .expect_err("missing project"),
            "Reload the milestone and try again."
        );
    }

    #[test]
    fn placement_options_follow_server_parent_and_dependency_gates() {
        let rows = vec![
            mile("planned", 1),
            mile("completed", 1),
            mile("cancelled", 1),
        ];
        let mut rows = rows;
        rows[0].id = "milestone-1".to_owned();
        rows[1].id = "milestone-2".to_owned();
        rows[2].id = "milestone-3".to_owned();
        let parents = parent_options(&rows, Some("milestone-1"));
        assert!(parents.is_empty());
        let deps = dependency_options(&rows, Some("milestone-1"));
        assert_eq!(
            deps.iter()
                .map(|row| row.id.clone())
                .collect::<Vec<String>>(),
            vec!["milestone-2".to_owned()]
        );
        let all_parents = parent_options(&rows, None);
        assert_eq!(all_parents.len(), 1);
        assert_eq!(all_parents[0].id, "milestone-1");
    }

    #[test]
    fn prerequisite_seed_keeps_current_offered_predecessors_in_order() {
        let mut rows = vec![
            mile("planned", 1),
            mile("completed", 1),
            mile("planned", 1),
            mile("cancelled", 1),
        ];
        rows[0].id = "milestone-1".to_owned();
        rows[1].id = "milestone-2".to_owned();
        rows[2].id = "milestone-3".to_owned();
        rows[3].id = "milestone-4".to_owned();
        let mut current = mile("planned", 2);
        current.id = "milestone-1".to_owned();
        current.depends_on_ids = vec![
            "milestone-3".to_owned(),
            "milestone-2".to_owned(),
            "milestone-4".to_owned(),
            "milestone-9".to_owned(),
            "milestone-1".to_owned(),
            "milestone-3".to_owned(),
        ];
        assert_eq!(
            prerequisite_seed(&current, &rows),
            vec!["milestone-3".to_owned(), "milestone-2".to_owned()]
        );
        current.depends_on_ids = Vec::new();
        assert!(prerequisite_seed(&current, &rows).is_empty());
    }

    #[test]
    fn blocked_predecessor_rows_open_only_incomplete_persisted_predecessors() {
        let mut rows = vec![
            mile("planned", 1),
            mile("completed", 1),
            mile("planned", 1),
            mile("planned", 1),
        ];
        rows[0].id = "milestone-1".to_owned();
        rows[0].title = "Foundation".to_owned();
        rows[1].id = "milestone-2".to_owned();
        rows[1].title = "Site prep".to_owned();
        rows[2].id = "milestone-3".to_owned();
        rows[2].title = "Survey".to_owned();
        rows[3].id = "milestone-4".to_owned();
        rows[3].title = "Foundation".to_owned();
        rows[3].project_id = "project-2".to_owned();
        let mut current = mile("planned", 2);
        current.id = "milestone-5".to_owned();
        current.title = "Frame".to_owned();
        current.depends_on_ids = vec![
            "milestone-2".to_owned(),
            "milestone-1".to_owned(),
            "milestone-4".to_owned(),
            "milestone-9".to_owned(),
            "milestone-5".to_owned(),
            "milestone-1".to_owned(),
        ];
        current.blocked_by = vec!["Site prep".to_owned(), "Foundation".to_owned()];
        let opened = blocked_predecessor_rows(&current, &rows);
        assert_eq!(
            opened.iter().map(|row| row.id.clone()).collect::<Vec<String>>(),
            vec!["milestone-1".to_owned()]
        );
        assert_eq!(opened[0].title, "Foundation");
        assert_eq!(opened[0].sub, "planned");
        current.blocked_by = vec!["Survey".to_owned()];
        assert!(blocked_predecessor_rows(&current, &rows).is_empty());
        current.blocked_by = Vec::new();
        assert!(blocked_predecessor_rows(&current, &rows).is_empty());
    }

    #[test]
    fn wbs_drafts_build_placement_or_reject_locally() {
        let key = create_key("0123456789abcdef0123456789abcdef");
        let (draft, placement) = create_wbs_draft(
            "project-1",
            "Pour slab",
            "",
            "2026-03-01",
            "user-2",
            Some("milestone-0"),
            "3",
            &["milestone-9".to_owned()],
            "Scope confirmed",
            &key,
        )
        .expect("wbs create draft");
        assert_eq!(draft.title, "Pour slab");
        assert_eq!(
            placement.parent_milestone_id.as_deref(),
            Some("milestone-0")
        );
        assert!(placement.parent_supplied);
        assert_eq!(placement.ordinal_position, Some(3));
        assert_eq!(
            placement.depends_on_milestone_ids,
            Some(vec!["milestone-9".to_owned()])
        );
        assert_eq!(
            create_wbs_draft(
                "project-1",
                "Pour slab",
                "",
                "2026-03-01",
                "user-2",
                None,
                "1000001",
                &[],
                "Scope confirmed",
                &key,
            ),
            Err("Enter an order between 0 and 1000000.".to_owned())
        );
        assert_eq!(
            create_wbs_draft(
                "project-1",
                "Pour slab",
                "",
                "2026-03-01",
                "user-2",
                None,
                "0",
                &["milestone-9".to_owned(), "milestone-9".to_owned()],
                "Scope confirmed",
                &key,
            ),
            Err("Prerequisite milestones must be unique current project milestones.".to_owned())
        );
        let mut current = mile("planned", 2);
        current.id = "milestone-1".to_owned();
        let (_, keep) = revise_wbs_draft(
            "project-1",
            &current,
            "Pour slab",
            "",
            "2026-03-01",
            "user-2",
            None,
            "",
            None,
            "Scope confirmed",
            &key,
        )
        .expect("keep revise draft");
        assert!(!keep.parent_supplied);
        assert_eq!(keep.ordinal_position, None);
        assert_eq!(keep.depends_on_milestone_ids, None);
        let (_, moved) = revise_wbs_draft(
            "project-1",
            &current,
            "Pour slab",
            "",
            "2026-03-01",
            "user-2",
            Some(None),
            "5",
            Some(&[]),
            "Scope confirmed",
            &key,
        )
        .expect("top-level revise draft");
        assert!(moved.parent_supplied);
        assert_eq!(moved.parent_milestone_id, None);
        assert_eq!(moved.ordinal_position, Some(5));
        assert_eq!(moved.depends_on_milestone_ids, Some(Vec::new()));
        assert_eq!(
            revise_wbs_draft(
                "project-1",
                &current,
                "Pour slab",
                "",
                "2026-03-01",
                "user-2",
                Some(Some("milestone-1")),
                "",
                None,
                "Scope confirmed",
                &key,
            ),
            Err("Choose a different parent package in this project.".to_owned())
        );
        assert_eq!(
            revise_wbs_draft(
                "project-1",
                &current,
                "Pour slab",
                "",
                "2026-03-01",
                "user-2",
                None,
                "",
                Some(&["milestone-1".to_owned()]),
                "Scope confirmed",
                &key,
            ),
            Err("A milestone cannot depend on itself.".to_owned())
        );
    }

    #[test]
    fn milestone_placed_readback_line_confirms_only_the_saved_placement() {
        let mut prior = mile("planned", 1);
        prior.id = "milestone-0".to_owned();
        prior.title = "Site prep".to_owned();
        let mut done = mile("planned", 1);
        done.title = "Pour slab".to_owned();
        done.description = "Ground floor".to_owned();
        done.due_at = 1_772_323_200_000;
        done.owner_user_id = "user-2".to_owned();
        done.depends_on = vec!["Site prep".to_owned()];
        done.depends_on_ids = vec!["milestone-0".to_owned()];
        done.ordinal_position = 2;
        let page = MilestonePage {
            items: vec![prior.clone(), done.clone()],
        };
        let ids = vec!["milestone-0".to_owned()];
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", " Pour slab ",
                " Ground floor ", "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &page,
            )
            .as_deref(),
            Some("Milestone milestone-1 is now planned (version 1), placed at top level at order 2. Prerequisites: Site prep.")
        );
        let mut blocked = done.clone();
        blocked.blocked_by = vec!["Site prep".to_owned()];
        let blocked_page = MilestonePage {
            items: vec![prior.clone(), blocked],
        };
        assert!(milestone_placed_readback_line(
            "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
            "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &blocked_page,
        )
        .is_some());
        let mut revised = done.clone();
        revised.state = "in_progress".to_owned();
        revised.version = 3;
        let revised_page = MilestonePage {
            items: vec![prior.clone(), revised],
        };
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 3, 3, "in_progress", "Pour slab",
                "Ground floor", "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &revised_page,
            )
            .as_deref(),
            Some("Milestone milestone-1 is now in_progress (version 3), placed at top level at order 2. Prerequisites: Site prep.")
        );
        let mut bare = done.clone();
        bare.depends_on = Vec::new();
        bare.depends_on_ids = Vec::new();
        let bare_page = MilestonePage {
            items: vec![bare],
        };
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &[], &bare_page,
            )
            .as_deref(),
            Some("Milestone milestone-1 is now planned (version 1), placed at top level at order 2. No prerequisites are recorded.")
        );
        let mut frac = done.clone();
        frac.due_at = 1_772_323_200_500;
        let frac_page = MilestonePage {
            items: vec![prior.clone(), frac],
        };
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00.500Z", None, 2, &ids, &frac_page,
            )
            .as_deref(),
            Some("Milestone milestone-1 is now planned (version 1), placed at top level at order 2. Prerequisites: Site prep.")
        );
        let mut stale = done.clone();
        stale.version = 2;
        let stale_page = MilestonePage {
            items: vec![stale],
        };
        let mut foreign = done.clone();
        foreign.project_id = "project-2".to_owned();
        let foreign_page = MilestonePage {
            items: vec![foreign],
        };
        let duplicate_page = MilestonePage {
            items: vec![done.clone(), done.clone()],
        };
        let mut ghost_blocked = done.clone();
        ghost_blocked.blocked_by = vec!["Ghost".to_owned()];
        let ghost_page = MilestonePage {
            items: vec![prior.clone(), ghost_blocked],
        };
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 3, 2, "in_progress", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &revised_page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 2, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &stale_page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &revised_page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &foreign_page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &duplicate_page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &ghost_page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour walls", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-9", "2026-03-01T00:00:00Z", None, 2, &ids, &page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-02T00:00:00Z", None, 2, &ids, &page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &[], &page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor", "user-2",
                "2026-03-01T00:00:00Z", None, 2, &ids, &page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "completed", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &page,
            ),
            None
        );
        let mut placed = done.clone();
        placed.parent_milestone_id = Some("milestone-0".to_owned());
        let placed_page = MilestonePage {
            items: vec![prior.clone(), placed],
        };
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", Some("milestone-0"), 2, &ids, &placed_page,
            )
            .as_deref(),
            Some("Milestone milestone-1 is now planned (version 1), placed under Site prep at order 2. Prerequisites: Site prep.")
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", Some("milestone-0"), 2, &ids, &page,
            ),
            None
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 3, &ids, &page,
            ),
            None
        );
        let mut renamed_prior = prior.clone();
        renamed_prior.title = "Site preparation".to_owned();
        let mut renamed_done = done.clone();
        renamed_done.depends_on = vec!["Site preparation".to_owned()];
        let renamed_page = MilestonePage {
            items: vec![renamed_prior, renamed_done],
        };
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &renamed_page,
            )
            .as_deref(),
            Some("Milestone milestone-1 is now planned (version 1), placed at top level at order 2. Prerequisites: Site preparation.")
        );
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2,
                &["ghost".to_owned()], &page,
            ),
            None
        );
        let mut foreign_prior = prior.clone();
        foreign_prior.project_id = "project-2".to_owned();
        let foreign_dep_page = MilestonePage {
            items: vec![foreign_prior, done.clone()],
        };
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &foreign_dep_page,
            ),
            None
        );
        let mut cancelled_prior = prior.clone();
        cancelled_prior.state = "cancelled".to_owned();
        let cancelled_dep_page = MilestonePage {
            items: vec![cancelled_prior, done.clone()],
        };
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &cancelled_dep_page,
            ),
            None
        );
        let mut duplicated = done.clone();
        duplicated.depends_on_ids = vec!["milestone-0".to_owned(), "milestone-0".to_owned()];
        duplicated.depends_on = vec!["Site prep".to_owned(), "Site prep".to_owned()];
        let duplicated_dep_page = MilestonePage {
            items: vec![prior.clone(), duplicated],
        };
        assert_eq!(
            milestone_placed_readback_line(
                "project-1", "milestone-1", 1, 1, "planned", "Pour slab", "Ground floor",
                "user-2", "2026-03-01T00:00:00Z", None, 2, &ids, &duplicated_dep_page,
            ),
            None
        );
    }

    fn log(state: &str, version: i64, is_actor: bool, can_review: bool) -> WorkLog {
        WorkLog {
            id: "log-1".to_owned(),
            project_id: "project-1".to_owned(),
            user_id: "user-2".to_owned(),
            work_date: "2026-01-14".to_owned(),
            minutes: 480,
            state: state.to_owned(),
            version,
            reviewed_by: String::new(),
            rejection_reason: String::new(),
            created_at: 1_768_435_200_000,
            updated_at: 1_768_435_200_000,
            is_actor,
            can_review,
        }
    }

    fn alloc(amount: &str) -> CostAllocation {
        CostAllocation {
            id: "alloc-1".to_owned(),
            project_id: "project-1".to_owned(),
            journal_line_id: "line-1".to_owned(),
            amount: amount.to_owned(),
            currency: "THB".to_owned(),
            journal_status: "posted".to_owned(),
            state: "draft".to_owned(),
            version: 1,
            created_by: "user-2".to_owned(),
            approved_by: String::new(),
            rejection_reason: String::new(),
            entry_date: "2026-01-10".to_owned(),
            journal_number: "JV-7".to_owned(),
            account_code: "5100".to_owned(),
            account_name: "Site costs".to_owned(),
            can_review: true,
            is_creator: false,
        }
    }

    #[test]
    fn milestone_move_readback_line_confirms_only_the_saved_move() {
        let mut parent = mile("planned", 1);
        parent.id = "milestone-0".to_owned();
        parent.title = "Site prep".to_owned();
        let moved = mile("planned", 2);
        let totals = crate::port::GraphTotals {
            approved_minutes: 0,
            cost_by_currency: Vec::new(),
        };
        let graph = ProjectGraph {
            project: proj("active", 1),
            packages: vec![
                GraphPackage {
                    milestone: parent.clone(),
                    wbs: "1".to_owned(),
                    depth: 0,
                    tasks: Vec::new(),
                    approved_minutes: 0,
                    cost_by_currency: Vec::new(),
                },
                GraphPackage {
                    milestone: moved.clone(),
                    wbs: "1.2".to_owned(),
                    depth: 1,
                    tasks: Vec::new(),
                    approved_minutes: 0,
                    cost_by_currency: Vec::new(),
                },
            ],
            tasks: Vec::new(),
            actuals: Vec::new(),
            edges: vec![crate::port::GraphEdge {
                from: "milestone-0".to_owned(),
                to: "milestone-1".to_owned(),
                kind: "contains".to_owned(),
            }],
            unassigned_tasks: Vec::new(),
            can_read_costs: false,
            is_project_owner: true,
            totals: totals.clone(),
        };
        let wbs = Wbs {
            project: proj("active", 1),
            milestones: vec![parent.clone(), moved.clone()],
        };
        assert_eq!(
            milestone_move_readback_line(
                "project-1",
                "milestone-1",
                2,
                "planned",
                Some(Some("milestone-0")),
                &graph,
                &wbs,
            )
            .as_deref(),
            Some("Milestone milestone-1 is now work package 1.2 under milestone-0 (version 2).")
        );
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", None, &graph, &wbs,
            )
            .as_deref(),
            Some("Milestone milestone-1 is now work package 1.2 (version 2).")
        );
        let top_graph = ProjectGraph {
            project: proj("active", 1),
            packages: vec![
                GraphPackage {
                    milestone: parent.clone(),
                    wbs: "1".to_owned(),
                    depth: 0,
                    tasks: Vec::new(),
                    approved_minutes: 0,
                    cost_by_currency: Vec::new(),
                },
                GraphPackage {
                    milestone: moved.clone(),
                    wbs: "2".to_owned(),
                    depth: 0,
                    tasks: Vec::new(),
                    approved_minutes: 0,
                    cost_by_currency: Vec::new(),
                },
            ],
            tasks: Vec::new(),
            actuals: Vec::new(),
            edges: Vec::new(),
            unassigned_tasks: Vec::new(),
            can_read_costs: false,
            is_project_owner: true,
            totals: totals.clone(),
        };
        assert_eq!(
            milestone_move_readback_line(
                "project-1",
                "milestone-1",
                2,
                "planned",
                Some(None),
                &top_graph,
                &wbs,
            )
            .as_deref(),
            Some("Milestone milestone-1 is now top-level work package 2 (version 2).")
        );
        assert_eq!(
            milestone_move_readback_line(
                "project-1",
                "milestone-1",
                2,
                "planned",
                Some(Some("milestone-0")),
                &top_graph,
                &wbs,
            ),
            None
        );
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", Some(None), &graph, &wbs,
            ),
            None
        );
        assert_eq!(
            milestone_move_readback_line(
                "project-1",
                "milestone-1",
                2,
                "planned",
                Some(Some("milestone-9")),
                &graph,
                &wbs,
            ),
            None
        );
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 3, "planned", None, &graph, &wbs,
            ),
            None
        );
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "in_progress", None, &graph, &wbs,
            ),
            None
        );
        assert_eq!(
            milestone_move_readback_line("", "milestone-1", 2, "planned", None, &graph, &wbs),
            None
        );
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 0, "planned", None, &graph, &wbs,
            ),
            None
        );
        let mut duplicate_graph = graph.clone();
        duplicate_graph.packages.push(graph.packages[1].clone());
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", None, &duplicate_graph, &wbs,
            ),
            None
        );
        let mut duplicate_code = graph.clone();
        duplicate_code.packages[0].wbs = "1.2".to_owned();
        assert_eq!(
            milestone_move_readback_line(
                "project-1",
                "milestone-1",
                2,
                "planned",
                Some(Some("milestone-0")),
                &duplicate_code,
                &wbs,
            ),
            None
        );
        let mut bad_tail = graph.clone();
        bad_tail.packages[1].wbs = "1.02".to_owned();
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", None, &bad_tail, &wbs,
            ),
            None
        );
        let mut bad_depth = graph.clone();
        bad_depth.packages[1].depth = 0;
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", None, &bad_depth, &wbs,
            ),
            None
        );
        let mut missing_edge = graph.clone();
        missing_edge.edges.clear();
        assert_eq!(
            milestone_move_readback_line(
                "project-1",
                "milestone-1",
                2,
                "planned",
                Some(Some("milestone-0")),
                &missing_edge,
                &wbs,
            ),
            None
        );
        let mut extra_edge = graph.clone();
        extra_edge.edges.push(crate::port::GraphEdge {
            from: "milestone-9".to_owned(),
            to: "milestone-1".to_owned(),
            kind: "contains".to_owned(),
        });
        assert_eq!(
            milestone_move_readback_line(
                "project-1",
                "milestone-1",
                2,
                "planned",
                Some(Some("milestone-0")),
                &extra_edge,
                &wbs,
            ),
            None
        );
        let mut stale_graph = graph.clone();
        stale_graph.packages[1].milestone.version = 1;
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", None, &stale_graph, &wbs,
            ),
            None
        );
        let mut foreign_graph = graph.clone();
        foreign_graph.project.id = "project-2".to_owned();
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", None, &foreign_graph, &wbs,
            ),
            None
        );
        let mut stale_wbs = wbs.clone();
        stale_wbs.milestones[1].version = 1;
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", None, &graph, &stale_wbs,
            ),
            None
        );
        let missing_wbs = Wbs {
            project: proj("active", 1),
            milestones: vec![parent.clone()],
        };
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", None, &graph, &missing_wbs,
            ),
            None
        );
        let mut duplicate_wbs = wbs.clone();
        duplicate_wbs.milestones.push(moved.clone());
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", None, &graph, &duplicate_wbs,
            ),
            None
        );
        let mut foreign_wbs = wbs.clone();
        foreign_wbs.project.id = "project-2".to_owned();
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", None, &graph, &foreign_wbs,
            ),
            None
        );
        assert_eq!(
            milestone_move_readback_line(
                "project-1", "milestone-1", 2, "planned", None, &top_graph, &wbs,
            )
            .as_deref(),
            Some("Milestone milestone-1 is now work package 2 (version 2).")
        );
    }

    #[test]
    fn actual_rows_and_selection() {
        let logs = WorkLogPage {
            items: vec![log("submitted", 1, false, true)],
        };
        let rows = work_log_rows(&logs);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "2026-01-14");
        assert_eq!(rows[0].sub, "submitted · user-2 · 480 min");
        assert_eq!(
            pick_work_log(&logs, "log-1"),
            Pick::Show("log-1".to_owned())
        );
        assert_eq!(
            pick_work_log(&logs, "gone"),
            Pick::Missing("gone".to_owned())
        );
        assert!(find_work_log(&logs, "log-1").is_some());
        let costs = CostAllocationPage {
            items: vec![alloc("150.00")],
        };
        let rows = cost_rows(&costs);
        assert_eq!(rows[0].title, "150.00 · THB");
        assert_eq!(rows[0].sub, "draft · JV-7 · 2026-01-10");
        assert_eq!(
            pick_cost(&costs, "alloc-1"),
            Pick::Show("alloc-1".to_owned())
        );
        assert_eq!(
            cost_rows(&CostAllocationPage { items: Vec::new() }).len(),
            0
        );
        let mut bare = alloc("");
        bare.currency = String::new();
        assert_eq!(cost_row(&bare).title, "JV-7");
    }

    #[test]
    fn log_review_gate_follows_owner_flag_and_state() {
        assert_eq!(
            log_actions(&log("submitted", 1, false, true)),
            vec!["approve", "reject"]
        );
        assert!(log_actions(&log("submitted", 1, true, false)).is_empty());
        assert!(log_actions(&log("approved", 2, false, true)).is_empty());
        assert!(log_actions(&log("rejected", 2, false, true)).is_empty());
        assert_eq!(decide_label("approve"), "Approve");
        assert_eq!(decide_label("reject"), "Reject");
        assert_eq!(decide_label("cancel"), "Decide");
    }

    #[test]
    fn save_work_log_draft_builds_or_rejects_locally() {
        let key = work_log_key("0123456789abcdef0123456789abcdef");
        let draft = save_work_log_draft("project-1", "2026-01-14", " 480 ", &key).expect("draft");
        assert_eq!(draft.work_date, "2026-01-14");
        assert_eq!(draft.minutes, 480);
        assert_eq!(draft.expected_id, None);
        assert_eq!(
            save_work_log_draft("project-1", "2026-02-30", "480", &key).expect_err("bad date"),
            "Enter a valid work date."
        );
        assert_eq!(
            save_work_log_draft("project-1", "2026-01-14", "0", &key).expect_err("zero minutes"),
            "Enter minutes between 1 and 1440."
        );
        assert_eq!(
            save_work_log_draft("project-1", "2026-01-14", "1441", &key).expect_err("over day"),
            "Enter minutes between 1 and 1440."
        );
        assert_eq!(
            save_work_log_draft("project-1", "2026-01-14", "soon", &key).expect_err("text minutes"),
            "Enter minutes between 1 and 1440."
        );
        assert_eq!(
            save_work_log_draft("", "2026-01-14", "480", &key).expect_err("missing project"),
            "Reload the project and try again."
        );
    }

    #[test]
    fn save_or_revise_work_log_draft_follows_own_same_date_entry() {
        let key = work_log_key("0123456789abcdef0123456789abcdef");
        let fresh = save_or_revise_work_log_draft("project-1", &[], "2026-01-14", "480", &key)
            .expect("fresh draft");
        assert_eq!(fresh.0.expected_id, None);
        assert_eq!(fresh.0.expected_version, None);
        assert_eq!(fresh.1, None);
        let rejected = log("rejected", 2, true, false);
        let revised = save_or_revise_work_log_draft(
            "project-1",
            &[rejected.clone()],
            "2026-01-14",
            "360",
            &key,
        )
        .expect("revise draft");
        assert_eq!(revised.0.expected_id.as_deref(), Some("log-1"));
        assert_eq!(revised.0.expected_version, Some(2));
        assert_eq!(revised.0.work_date, "2026-01-14");
        assert_eq!(revised.0.minutes, 360);
        assert_eq!(revised.1.as_ref().map(|prior| prior.id.as_str()), Some("log-1"));
        assert_eq!(revised.1.as_ref().map(|prior| prior.version), Some(2));
        for state in ["submitted", "approved"] {
            let existing = log(state, 1, true, false);
            assert!(work_log_date_blocked(&[existing.clone()], "2026-01-14"));
            assert_eq!(
                save_or_revise_work_log_draft("project-1", &[existing], "2026-01-14", "360", &key)
                    .expect_err("duplicate date"),
                "This project already has a time entry for that date."
            );
        }
        let foreign = log("submitted", 1, false, true);
        assert!(!work_log_date_blocked(&[foreign], "2026-01-14"));
        assert!(!work_log_date_blocked(&[rejected], "2026-01-14"));
        assert!(!work_log_date_blocked(&[], "2026-02-30"));
    }

    #[test]
    fn work_log_save_readback_line_confirms_only_the_recorded_save() {
        let key = work_log_key("0123456789abcdef0123456789abcdef");
        let draft = save_work_log_draft("project-1", "2026-01-14", " 480 ", &key).expect("draft");
        let receipt = crate::port::WorkLogReceipt {
            id: format!("project-time-{key}"),
            version: 1,
            state: "submitted".to_owned(),
        };
        let mut saved = log("submitted", 1, true, false);
        saved.id = receipt.id.clone();
        let page = WorkLogPage {
            items: vec![saved.clone()],
        };
        assert_eq!(
            work_log_save_readback_line(&draft, &receipt, None, &page),
            Some(format!(
                "Recorded time entry for project project-1: entry {} is submitted (version 1).",
                receipt.id
            ))
        );
        let prior = log("rejected", 2, true, false);
        let revise_key = work_log_key("fedcba9876543210fedcba9876543210");
        let revise_draft =
            revise_work_log_draft("project-1", &prior, "600", &revise_key).expect("revise draft");
        let revise_receipt = crate::port::WorkLogReceipt {
            id: prior.id.clone(),
            version: 3,
            state: "submitted".to_owned(),
        };
        let mut revised = log("submitted", 3, true, false);
        revised.minutes = 600;
        let revise_page = WorkLogPage {
            items: vec![revised.clone()],
        };
        assert_eq!(
            work_log_save_readback_line(&revise_draft, &revise_receipt, Some(&prior), &revise_page),
            Some(
                "Recorded time entry for project project-1: entry log-1 is submitted (version 3)."
                    .to_owned()
            )
        );
        let mut stale = saved.clone();
        stale.version = 2;
        let mut moved = saved.clone();
        moved.state = "approved".to_owned();
        let mut foreign = saved.clone();
        foreign.project_id = "project-2".to_owned();
        let mut changed_minutes = saved.clone();
        changed_minutes.minutes = 481;
        let mut changed_date = saved.clone();
        changed_date.work_date = "2026-01-15".to_owned();
        let mut not_actor = saved.clone();
        not_actor.is_actor = false;
        let mut reviewed = saved.clone();
        reviewed.reviewed_by = "user-1".to_owned();
        let mut rejected = saved.clone();
        rejected.rejection_reason = "Wrong day".to_owned();
        for item in [
            stale,
            moved,
            foreign,
            changed_minutes,
            changed_date,
            not_actor,
            reviewed,
            rejected,
        ] {
            let refused = WorkLogPage { items: vec![item] };
            assert_eq!(
                work_log_save_readback_line(&draft, &receipt, None, &refused),
                None
            );
        }
        let duplicate = WorkLogPage {
            items: vec![saved.clone(), saved.clone()],
        };
        assert_eq!(
            work_log_save_readback_line(&draft, &receipt, None, &duplicate),
            None
        );
        assert_eq!(
            work_log_save_readback_line(
                &draft,
                &receipt,
                None,
                &WorkLogPage { items: Vec::new() }
            ),
            None
        );
        for bad_receipt in [
            crate::port::WorkLogReceipt {
                id: "project-time-other".to_owned(),
                version: 1,
                state: "submitted".to_owned(),
            },
            crate::port::WorkLogReceipt {
                id: receipt.id.clone(),
                version: 2,
                state: "submitted".to_owned(),
            },
            crate::port::WorkLogReceipt {
                id: receipt.id.clone(),
                version: 1,
                state: "approved".to_owned(),
            },
        ] {
            assert_eq!(
                work_log_save_readback_line(&draft, &bad_receipt, None, &page),
                None
            );
        }
        assert_eq!(
            work_log_save_readback_line(&draft, &receipt, Some(&prior), &page),
            None
        );
        assert_eq!(
            work_log_save_readback_line(&revise_draft, &revise_receipt, None, &revise_page),
            None
        );
        let mut other_user = revised.clone();
        other_user.user_id = "user-9".to_owned();
        assert_eq!(
            work_log_save_readback_line(
                &revise_draft,
                &revise_receipt,
                Some(&prior),
                &WorkLogPage {
                    items: vec![other_user]
                }
            ),
            None
        );
        for blocked_prior in [
            log("submitted", 2, true, false),
            log("approved", 2, true, false),
            log("rejected", 2, false, true),
        ] {
            assert_eq!(
                work_log_save_readback_line(
                    &revise_draft,
                    &revise_receipt,
                    Some(&blocked_prior),
                    &revise_page
                ),
                None
            );
        }
        let mut moved_prior = prior.clone();
        moved_prior.version = 5;
        assert_eq!(
            work_log_save_readback_line(
                &revise_draft,
                &revise_receipt,
                Some(&moved_prior),
                &revise_page
            ),
            None
        );
    }

    #[test]
    fn revise_work_log_draft_only_for_own_rejected_entry() {
        let key = work_log_key("0123456789abcdef0123456789abcdef");
        let rejected = log("rejected", 2, true, false);
        assert!(log_revisable(&rejected));
        let draft = revise_work_log_draft("project-1", &rejected, "360", &key).expect("draft");
        assert_eq!(draft.expected_id.as_deref(), Some("log-1"));
        assert_eq!(draft.expected_version, Some(2));
        assert_eq!(draft.work_date, "2026-01-14");
        assert_eq!(draft.minutes, 360);
        for blocked in [
            log("submitted", 1, true, false),
            log("approved", 2, true, false),
            log("rejected", 2, false, true),
        ] {
            assert!(!log_revisable(&blocked));
            assert_eq!(
                revise_work_log_draft("project-1", &blocked, "360", &key)
                    .expect_err("blocked revise"),
                "Reload the time entry and try again."
            );
        }
    }

    #[test]
    fn decide_draft_builds_or_rejects_locally() {
        let key = decide_key("0123456789abcdef0123456789abcdef", 1);
        let submitted = log("submitted", 1, false, true);
        let draft =
            decide_draft("project-1", &submitted, "approve", "Checked diary", &key).expect("draft");
        assert_eq!(draft.log_id, "log-1");
        assert_eq!(draft.expected_version, 1);
        assert_eq!(
            decide_draft("project-1", &submitted, "cancel", "Checked diary", &key)
                .expect_err("bad action"),
            "Choose an action available for this time entry."
        );
        assert_eq!(
            decide_draft("project-1", &submitted, "reject", " no ", &key)
                .expect_err("short reason"),
            "Enter a reason of 3 to 2000 characters."
        );
        let own_entry = log("submitted", 1, true, false);
        assert_eq!(
            decide_draft("project-1", &own_entry, "approve", "Checked diary", &key)
                .expect_err("self review"),
            "Choose an action available for this time entry."
        );
    }

    #[test]
    fn actuals_totals_count_only_approved_and_posted() {
        let logs = WorkLogPage {
            items: vec![
                log("approved", 2, true, false),
                log("submitted", 1, false, true),
                log("approved", 2, true, false),
            ],
        };
        assert_eq!(actuals_work_log_totals_line(&logs), "960 approved minutes");
        let mut approved = alloc("150.00");
        approved.state = "approved".to_owned();
        let mut reversed = alloc("50.00");
        reversed.state = "approved".to_owned();
        reversed.journal_status = "reversed".to_owned();
        let page = CostAllocationPage {
            items: vec![approved, reversed, alloc("75.00")],
        };
        assert_eq!(
            actuals_cost_totals_line(&page),
            "Approved costs \u{b7} THB 15000"
        );
    }

    #[test]
    fn cost_review_gate_follows_creator_flag_and_state() {
        assert_eq!(cost_actions(&alloc("150.00")), vec!["approve", "reject"]);
        let own = CostAllocation {
            can_review: false,
            is_creator: true,
            ..alloc("150.00")
        };
        assert!(cost_actions(&own).is_empty());
        let decided = CostAllocation {
            state: "approved".to_owned(),
            version: 2,
            ..alloc("150.00")
        };
        assert!(cost_actions(&decided).is_empty());
        let rejected = CostAllocation {
            state: "rejected".to_owned(),
            version: 2,
            ..alloc("150.00")
        };
        assert!(cost_actions(&rejected).is_empty());
    }

    #[test]
    fn cost_decide_draft_builds_or_rejects_locally() {
        let key = cost_decide_key("0123456789abcdef0123456789abcdef", 1);
        let draft_alloc = alloc("150.00");
        let draft = cost_decide_draft(
            "project-1",
            &draft_alloc,
            "approve",
            "Checked against posted journal",
            &key,
        )
        .expect("draft");
        assert_eq!(draft.allocation_id, "alloc-1");
        assert_eq!(draft.expected_version, 1);
        assert_eq!(
            cost_decide_draft(
                "project-1",
                &draft_alloc,
                "cancel",
                "Checked against posted journal",
                &key,
            )
            .expect_err("bad action"),
            "Choose an action available for this cost allocation."
        );
        assert_eq!(
            cost_decide_draft("project-1", &draft_alloc, "reject", " no ", &key)
                .expect_err("short reason"),
            "Enter a reason of 3 to 2000 characters."
        );
        let own = CostAllocation {
            can_review: false,
            is_creator: true,
            ..alloc("150.00")
        };
        assert_eq!(
            cost_decide_draft(
                "project-1",
                &own,
                "approve",
                "Checked against posted journal",
                &key,
            )
            .expect_err("self review"),
            "Choose an action available for this cost allocation."
        );
        assert_eq!(
            cost_decide_draft(
                "",
                &draft_alloc,
                "approve",
                "Checked against posted journal",
                &key,
            )
            .expect_err("missing project"),
            "Reload the cost allocation and try again."
        );
    }

    fn source(remaining_minor: &str, remaining: &str) -> CostSource {
        CostSource {
            source_line_id: "line-1".to_owned(),
            journal_id: "journal-1".to_owned(),
            journal_number: "JV-7".to_owned(),
            entry_date: "2026-01-10".to_owned(),
            currency: "THB".to_owned(),
            account_id: "acct-1".to_owned(),
            account_code: "5100".to_owned(),
            account_name: "Site costs".to_owned(),
            description: "Materials".to_owned(),
            debit_minor: "15000".to_owned(),
            remaining_minor: remaining_minor.to_owned(),
            debit: "150".to_owned(),
            remaining: remaining.to_owned(),
        }
    }

    #[test]
    fn cost_source_rows_and_selection() {
        let page = CostSourcePage {
            items: vec![source("9000", "90")],
        };
        let rows = cost_source_rows(&page);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "90 · THB");
        assert_eq!(rows[0].sub, "JV-7 · 2026-01-10 · 5100");
        assert_eq!(
            pick_cost_source(&page, "line-1"),
            Pick::Show("line-1".to_owned())
        );
        assert_eq!(
            pick_cost_source(&page, "gone"),
            Pick::Missing("gone".to_owned())
        );
        assert!(find_cost_source(&page, "line-1").is_some());
        assert!(find_cost_source(&page, "gone").is_none());
        let empty = CostSourcePage { items: Vec::new() };
        assert!(cost_source_rows(&empty).is_empty());
        assert!(source_allocatable(&source("9000", "90")));
        assert!(!source_allocatable(&source("0", "0")));
        assert_eq!(source_remaining_minor(&source("9000", "90")), Some(9000));
        assert_eq!(source_remaining_minor(&source("nine", "90")), None);
    }

    #[test]
    fn create_cost_draft_caps_at_remaining_and_validates() {
        let key = create_cost_key("0123456789abcdef0123456789abcdef");
        let found = source("9000", "90");
        let draft = create_cost_draft("project-1", &found, " 90 ", &key).expect("draft");
        assert_eq!(draft.project_id, "project-1");
        assert_eq!(draft.source_line_id, "line-1");
        assert_eq!(draft.amount, "90");
        assert_eq!(draft.expected_version, None);
        assert_eq!(draft.expected_id, None);
        assert_eq!(
            create_cost_draft("project-1", &found, "90.01", &key).expect_err("over remaining"),
            "Enter an amount no greater than the remaining balance."
        );
        assert_eq!(
            create_cost_draft("project-1", &found, "0", &key).expect_err("zero amount"),
            "Enter an amount greater than zero with up to two decimals."
        );
        assert_eq!(
            create_cost_draft("project-1", &found, "1.005", &key).expect_err("three decimals"),
            "Enter an amount greater than zero with up to two decimals."
        );
        assert_eq!(
            create_cost_draft("project-1", &found, "abc", &key).expect_err("text amount"),
            "Enter an amount greater than zero with up to two decimals."
        );
        assert_eq!(
            create_cost_draft("project-1", &source("0", "0"), "1", &key)
                .expect_err("fully allocated"),
            "This expense line is fully allocated."
        );
        assert_eq!(
            create_cost_draft("project-1", &found, "1", "short key").expect_err("bad key"),
            "Reload the cost allocations and try again."
        );
        assert_eq!(
            create_cost_draft("", &found, "1", &key).expect_err("missing project"),
            "Reload the project and try again."
        );
    }

    #[test]
    fn revise_cost_draft_only_for_own_rejected_allocation() {
        let key = revise_cost_key("0123456789abcdef0123456789abcdef", 2);
        let mut own = alloc("150.00");
        own.state = "rejected".to_owned();
        own.is_creator = true;
        own.can_review = false;
        own.version = 2;
        assert!(cost_revisable(&own));
        let draft = revise_cost_draft("project-1", &own, " 45.50 ", &key).expect("draft");
        assert_eq!(draft.source_line_id, "line-1");
        assert_eq!(draft.amount, "45.50");
        assert_eq!(draft.expected_id, Some("alloc-1".to_owned()));
        assert_eq!(draft.expected_version, Some(2));
        assert_eq!(
            revise_cost_draft("project-1", &alloc("150.00"), "1", &key).expect_err("draft state"),
            "Reload the cost allocation and try again."
        );
        let mut other = own.clone();
        other.is_creator = false;
        assert!(!cost_revisable(&other));
        assert_eq!(
            revise_cost_draft("project-1", &other, "1", &key).expect_err("not creator"),
            "Reload the cost allocation and try again."
        );
        assert_eq!(
            revise_cost_draft("project-1", &own, "0", &key).expect_err("zero amount"),
            "Enter an amount greater than zero with up to two decimals."
        );
        assert_eq!(
            revise_cost_draft("", &own, "1", &key).expect_err("missing project"),
            "Reload the cost allocation and try again."
        );
    }

    #[test]
    fn cost_revise_display_line_wires_project_version_and_currency_precision() {
        let mut own = alloc("150");
        own.state = "rejected".to_owned();
        own.is_creator = true;
        own.version = 2;
        assert_eq!(
            cost_revise_display_line("project-1", 7, &own),
            Some(
                "Amount 150.00 THB · Project version 7 · Version 2 · Only your own rejected allocation can be revised. The server re-checks state, version and the remaining balance."
                    .to_owned()
            )
        );
        own.amount = "45.5".to_owned();
        assert_eq!(
            cost_revise_display_line("project-1", 7, &own)
                .map(|line| line.contains("45.50 THB")),
            Some(true)
        );
        own.amount = "1.005".to_owned();
        assert_eq!(cost_revise_display_line("project-1", 7, &own), None);
        own.amount = "0".to_owned();
        assert_eq!(cost_revise_display_line("project-1", 7, &own), None);
        own.amount = "150.00".to_owned();
        assert_eq!(cost_revise_display_line("project-1", 0, &own), None);
        assert_eq!(cost_revise_display_line("project-1", -1, &own), None);
        assert_eq!(cost_revise_display_line("project-2", 7, &own), None);
        own.currency = String::new();
        assert_eq!(cost_revise_display_line("project-1", 7, &own), None);
        own.currency = "THB".to_owned();
        own.state = "draft".to_owned();
        assert_eq!(cost_revise_display_line("project-1", 7, &own), None);
    }

    #[test]
    fn cost_commit_readback_line_confirms_only_the_saved_commitment() {
        let key = create_cost_key("0123456789abcdef0123456789abcdef");
        let before_source = source("9000", "90");
        let draft = create_cost_draft("project-1", &before_source, "60", &key).expect("draft");
        let receipt = CreateCostReceipt {
            id: format!("project-cost-{key}"),
            version: 1,
            state: "draft".to_owned(),
        };
        let mut saved = alloc("60");
        saved.id = receipt.id.clone();
        let after_source = source("3000", "30");
        let want = format!(
            "Allocation {} is draft (version 1). 60 THB committed against JV-7 debit 150 THB; remaining 30 THB.",
            receipt.id
        );
        assert_eq!(
            cost_commit_readback_line(
                "project-1",
                None,
                Some(&before_source),
                &draft,
                &receipt,
                &saved,
                Some(&after_source)
            )
            .as_deref(),
            Some(want.as_str())
        );
        let full_draft =
            create_cost_draft("project-1", &before_source, "90", &key).expect("full draft");
        let mut full_saved = alloc("90");
        full_saved.id = receipt.id.clone();
        let want_full = format!(
            "Allocation {} is draft (version 1). 90 THB committed against JV-7 debit 150 THB; remaining 0 THB.",
            receipt.id
        );
        assert_eq!(
            cost_commit_readback_line(
                "project-1",
                None,
                Some(&before_source),
                &full_draft,
                &receipt,
                &full_saved,
                None
            )
            .as_deref(),
            Some(want_full.as_str())
        );
        let revise_key = revise_cost_key("0123456789abcdef0123456789abcdef", 2);
        let mut own = alloc("150.00");
        own.state = "rejected".to_owned();
        own.is_creator = true;
        own.version = 2;
        let revise_draft =
            revise_cost_draft("project-1", &own, "45.50", &revise_key).expect("revise draft");
        let revise_receipt = CreateCostReceipt {
            id: "alloc-1".to_owned(),
            version: 3,
            state: "draft".to_owned(),
        };
        let mut revised = alloc("45.50");
        revised.version = 3;
        assert_eq!(
            cost_commit_readback_line(
                "project-1",
                Some(&own),
                None,
                &revise_draft,
                &revise_receipt,
                &revised,
                Some(&before_source)
            )
            .as_deref(),
            Some(
                "Allocation alloc-1 is draft (version 3). 45.50 THB committed against JV-7 debit 150 THB; remaining 90 THB."
            )
        );
        let mut stale = saved.clone();
        stale.version = 2;
        assert_eq!(
            cost_commit_readback_line("project-1", None, Some(&before_source), &draft, &receipt, &stale, Some(&after_source)),
            None
        );
        let mut moved = saved.clone();
        moved.state = "approved".to_owned();
        assert_eq!(
            cost_commit_readback_line("project-1", None, Some(&before_source), &draft, &receipt, &moved, Some(&after_source)),
            None
        );
        let mut foreign = saved.clone();
        foreign.project_id = "project-2".to_owned();
        assert_eq!(
            cost_commit_readback_line("project-1", None, Some(&before_source), &draft, &receipt, &foreign, Some(&after_source)),
            None
        );
        let mut changed = saved.clone();
        changed.amount = "61".to_owned();
        assert_eq!(
            cost_commit_readback_line("project-1", None, Some(&before_source), &draft, &receipt, &changed, Some(&after_source)),
            None
        );
        let mut changed_currency = saved.clone();
        changed_currency.currency = "EUR".to_owned();
        assert_eq!(
            cost_commit_readback_line("project-1", None, Some(&before_source), &draft, &receipt, &changed_currency, Some(&after_source)),
            None
        );
        let mut unposted = saved.clone();
        unposted.journal_status = "reversed".to_owned();
        assert_eq!(
            cost_commit_readback_line("project-1", None, Some(&before_source), &draft, &receipt, &unposted, Some(&after_source)),
            None
        );
        let wrong_remaining = source("4000", "40");
        assert_eq!(
            cost_commit_readback_line("project-1", None, Some(&before_source), &draft, &receipt, &saved, Some(&wrong_remaining)),
            None
        );
        let mut changed_debit = source("3000", "30");
        changed_debit.debit_minor = "16000".to_owned();
        changed_debit.debit = "160".to_owned();
        assert_eq!(
            cost_commit_readback_line("project-1", None, Some(&before_source), &draft, &receipt, &saved, Some(&changed_debit)),
            None
        );
        assert_eq!(
            cost_commit_readback_line("project-1", None, Some(&before_source), &draft, &receipt, &saved, None),
            None
        );
        assert_eq!(
            cost_commit_readback_line("project-1", Some(&own), None, &revise_draft, &revise_receipt, &revised, None),
            None
        );
        let low_source = source("12000", "120");
        assert_eq!(
            cost_commit_readback_line("project-1", Some(&own), None, &revise_draft, &revise_receipt, &revised, Some(&low_source)),
            None
        );
        let mut draft_before = own.clone();
        draft_before.state = "draft".to_owned();
        assert_eq!(
            cost_commit_readback_line("project-1", Some(&draft_before), None, &revise_draft, &revise_receipt, &revised, Some(&before_source)),
            None
        );
        let mut wrong_receipt = receipt.clone();
        wrong_receipt.id = "project-cost-other".to_owned();
        let mut wrong_saved = saved.clone();
        wrong_saved.id = wrong_receipt.id.clone();
        assert_eq!(
            cost_commit_readback_line("project-1", None, Some(&before_source), &draft, &wrong_receipt, &wrong_saved, Some(&after_source)),
            None
        );
        assert_eq!(
            cost_commit_readback_line("", None, Some(&before_source), &draft, &receipt, &saved, Some(&after_source)),
            None
        );
    }


    #[test]
    fn cost_decide_readback_line_confirms_only_the_recorded_decision() {
        let before = alloc("150.00");
        let approved_receipt = DecideCostReceipt {
            id: "alloc-1".to_owned(),
            version: 2,
            state: "approved".to_owned(),
        };
        let mut approved = before.clone();
        approved.state = "approved".to_owned();
        approved.version = 2;
        approved.approved_by = "user-9".to_owned();
        assert_eq!(
            cost_decide_readback_line("project-1", &before, &approved_receipt, &approved).as_deref(),
            Some("Recorded cost decision for project project-1: JV-7 THB 150.00 is approved.")
        );
        let rejected_receipt = DecideCostReceipt {
            id: "alloc-1".to_owned(),
            version: 2,
            state: "rejected".to_owned(),
        };
        let mut rejected = before.clone();
        rejected.state = "rejected".to_owned();
        rejected.version = 2;
        rejected.rejection_reason = "Please correct this allocation.".to_owned();
        assert_eq!(
            cost_decide_readback_line("project-1", &before, &rejected_receipt, &rejected).as_deref(),
            Some("Recorded cost decision for project project-1: JV-7 THB 150.00 is rejected.")
        );
        let mut stale = approved.clone();
        stale.version = 3;
        assert_eq!(cost_decide_readback_line("project-1", &before, &approved_receipt, &stale), None);
        let mut moved = approved.clone();
        moved.state = "draft".to_owned();
        assert_eq!(cost_decide_readback_line("project-1", &before, &approved_receipt, &moved), None);
        let mut foreign = approved.clone();
        foreign.id = "alloc-2".to_owned();
        assert_eq!(cost_decide_readback_line("project-1", &before, &approved_receipt, &foreign), None);
        let mut other_project = approved.clone();
        other_project.project_id = "project-2".to_owned();
        assert_eq!(cost_decide_readback_line("project-1", &before, &approved_receipt, &other_project), None);
        let mut changed_amount = approved.clone();
        changed_amount.amount = "151.00".to_owned();
        assert_eq!(cost_decide_readback_line("project-1", &before, &approved_receipt, &changed_amount), None);
        let mut changed_currency = approved.clone();
        changed_currency.currency = "USD".to_owned();
        assert_eq!(cost_decide_readback_line("project-1", &before, &approved_receipt, &changed_currency), None);
        let mut changed_line = approved.clone();
        changed_line.journal_line_id = "line-2".to_owned();
        assert_eq!(cost_decide_readback_line("project-1", &before, &approved_receipt, &changed_line), None);
        let mut changed_journal = approved.clone();
        changed_journal.journal_number = "JV-8".to_owned();
        assert_eq!(cost_decide_readback_line("project-1", &before, &approved_receipt, &changed_journal), None);
        let mut unposted = approved.clone();
        unposted.journal_status = "reversed".to_owned();
        assert_eq!(cost_decide_readback_line("project-1", &before, &approved_receipt, &unposted), None);
        let mut no_approver = approved.clone();
        no_approver.approved_by = String::new();
        assert_eq!(cost_decide_readback_line("project-1", &before, &approved_receipt, &no_approver), None);
        let mut self_approved = approved.clone();
        self_approved.approved_by = "user-2".to_owned();
        assert_eq!(cost_decide_readback_line("project-1", &before, &approved_receipt, &self_approved), None);
        let mut no_reason = rejected.clone();
        no_reason.rejection_reason = String::new();
        assert_eq!(cost_decide_readback_line("project-1", &before, &rejected_receipt, &no_reason), None);
        assert_eq!(cost_decide_readback_line("", &before, &approved_receipt, &approved), None);
        let wrong_receipt = DecideCostReceipt {
            id: "alloc-2".to_owned(),
            version: 2,
            state: "approved".to_owned(),
        };
        assert_eq!(cost_decide_readback_line("project-1", &before, &wrong_receipt, &approved), None);
    }

    #[test]
    fn actual_drafts_reject_records_from_another_project() {
        let log_key = work_log_key("0123456789abcdef0123456789abcdef");
        let decide_log_key = decide_key("0123456789abcdef0123456789abcdef", 1);
        let mut rejected_log = log("rejected", 2, true, false);
        rejected_log.project_id = "project-2".to_owned();
        assert!(log_revisable(&rejected_log));
        assert_eq!(
            revise_work_log_draft("project-1", &rejected_log, "360", &log_key)
                .expect_err("cross-project revise log"),
            "Reload the time entry and try again."
        );
        let mut submitted_log = log("submitted", 1, false, true);
        submitted_log.project_id = "project-2".to_owned();
        assert_eq!(
            decide_draft(
                "project-1",
                &submitted_log,
                "approve",
                "Checked diary",
                &decide_log_key,
            )
            .expect_err("cross-project decide log"),
            "Reload the time entry and try again."
        );
        let cost_key = cost_decide_key("0123456789abcdef0123456789abcdef", 1);
        let mut draft_alloc = alloc("150.00");
        draft_alloc.project_id = "project-2".to_owned();
        assert_eq!(
            cost_decide_draft(
                "project-1",
                &draft_alloc,
                "approve",
                "Checked against posted journal",
                &cost_key,
            )
            .expect_err("cross-project decide cost"),
            "Reload the cost allocation and try again."
        );
        let revise_key = revise_cost_key("0123456789abcdef0123456789abcdef", 2);
        let mut rejected_alloc = alloc("150.00");
        rejected_alloc.project_id = "project-2".to_owned();
        rejected_alloc.state = "rejected".to_owned();
        rejected_alloc.is_creator = true;
        rejected_alloc.can_review = false;
        rejected_alloc.version = 2;
        assert!(cost_revisable(&rejected_alloc));
        assert_eq!(
            revise_cost_draft("project-1", &rejected_alloc, "45.50", &revise_key)
                .expect_err("cross-project revise cost"),
            "Reload the cost allocation and try again."
        );
        rejected_log.project_id = "project-1".to_owned();
        assert!(revise_work_log_draft("project-1", &rejected_log, "360", &log_key).is_ok());
        submitted_log.project_id = "project-1".to_owned();
        assert!(decide_draft(
            "project-1",
            &submitted_log,
            "approve",
            "Checked diary",
            &decide_log_key,
        )
        .is_ok());
        draft_alloc.project_id = "project-1".to_owned();
        assert!(cost_decide_draft(
            "project-1",
            &draft_alloc,
            "approve",
            "Checked against posted journal",
            &cost_key,
        )
        .is_ok());
        rejected_alloc.project_id = "project-1".to_owned();
        assert!(revise_cost_draft("project-1", &rejected_alloc, "45.50", &revise_key).is_ok());
    }

    #[test]
    fn scoped_drafts_reject_records_from_another_project() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let handoff_key = decide_handoff_key(nonce, 1);
        let mut foreign_handoff = hoff("pending", false, true, false);
        foreign_handoff.project_id = "project-2".to_owned();
        assert_eq!(
            decide_handoff_draft(
                "project-1",
                5,
                &foreign_handoff,
                Some("handoff_pending"),
                "accept-handoff",
                "Checked snapshot",
                &handoff_key,
            )
            .expect_err("cross-project handoff"),
            "Reload the handoffs and try again."
        );
        let mut foreign_mile = mile("in_progress", 2);
        foreign_mile.project_id = "project-2".to_owned();
        foreign_mile.due_at = 1_772_343_000_500;
        let assign_key = assign_task_key(nonce);
        assert_eq!(
            assign_task_draft(
                "project-1",
                5,
                &foreign_mile,
                "task-1",
                "1",
                "0",
                "Bind task to milestone",
                &assign_key,
            )
            .expect_err("cross-project assign"),
            "Reload the work breakdown and try again."
        );
        let link_key = link_actual_key(nonce);
        let source = ActualOption {
            kind: "work_log",
            id: "log-1".to_owned(),
            version: 1,
        };
        assert_eq!(
            link_actual_draft(
                "project-1",
                5,
                &foreign_mile,
                &source,
                "Link approved time",
                &link_key,
            )
            .expect_err("cross-project link"),
            "Reload the work breakdown and try again."
        );
        let trans_key = transition_key(nonce, 2);
        assert_eq!(
            transition_draft("project-1", &foreign_mile, "complete", "Work finished", &trans_key)
                .expect_err("cross-project transition"),
            "Reload the milestone and try again."
        );
        let rev_key = revise_key(nonce, 2);
        assert_eq!(
            revise_draft(
                "project-1",
                &foreign_mile,
                "Pour slab",
                "",
                "2026-03-01",
                "user-2",
                "Scope confirmed",
                &rev_key,
            )
            .expect_err("cross-project revise"),
            "Reload the milestone and try again."
        );
        foreign_handoff.project_id = "project-1".to_owned();
        assert!(decide_handoff_draft(
            "project-1",
            5,
            &foreign_handoff,
            Some("handoff_pending"),
            "accept-handoff",
            "Checked snapshot",
            &handoff_key,
        )
        .is_ok());
        foreign_mile.project_id = "project-1".to_owned();
        assert!(assign_task_draft(
            "project-1",
            5,
            &foreign_mile,
            "task-1",
            "1",
            "0",
            "Bind task to milestone",
            &assign_key,
        )
        .is_ok());
        assert!(link_actual_draft(
            "project-1",
            5,
            &foreign_mile,
            &source,
            "Link approved time",
            &link_key,
        )
        .is_ok());
        assert!(transition_draft(
            "project-1",
            &foreign_mile,
            "complete",
            "Work finished",
            &trans_key
        )
        .is_ok());
        assert!(revise_draft(
            "project-1",
            &foreign_mile,
            "Pour slab",
            "",
            "2026-03-01",
            "user-2",
            "Scope confirmed",
            &rev_key,
        )
        .is_ok());
    }

    fn worker_view() -> WorkerStartupView {
        WorkerStartupView {
            company_id: "company-1".to_owned(),
            available: true,
            schema_available: true,
            context_key: Some("a".repeat(64)),
            account: Some(WorkerAccount {
                id: "account-1".to_owned(),
                name: "Ada Lovelace".to_owned(),
                email: "ada@example.com".to_owned(),
            }),
            person: Some(crate::port::WorkerPersonRef {
                id: "person-1".to_owned(),
                legal_name: "Ada Lovelace".to_owned(),
                version: 2,
            }),
            engagement: Some(crate::port::WorkerEngagement {
                id: "engagement-1".to_owned(),
                version: 3,
                status: "active".to_owned(),
                branch_id: Some("branch-1".to_owned()),
                department_id: None,
                position_id: None,
                level_id: None,
                manager_person_id: None,
                start_date: "2026-01-05".to_owned(),
                currency: "THB".to_owned(),
                job_title: "Builder".to_owned(),
            }),
            placement: Some(crate::port::WorkerPlacementRef {
                id: "case-1".to_owned(),
                status: "scheduled".to_owned(),
                version: 2,
                effective_at: 1_768_435_200_000,
            }),
            readiness: "placement-pending".to_owned(),
            can_prepare: true,
            can_link: true,
            can_preview_placement: true,
            can_submit_placement: true,
            can_cancel_placement: true,
            branches: vec![crate::port::WorkerBranch {
                id: "branch-1".to_owned(),
                name: "Bangkok".to_owned(),
            }],
            departments: vec![crate::port::WorkerDepartment {
                id: "department-1".to_owned(),
                branch_id: Some("branch-1".to_owned()),
                name: "Operations".to_owned(),
            }],
            levels: vec![crate::port::WorkerLevel {
                id: "level-1".to_owned(),
                name: "Level 1".to_owned(),
            }],
            positions: vec![crate::port::WorkerPosition {
                id: "position-1".to_owned(),
                title: "Builder".to_owned(),
                branch_id: Some("branch-1".to_owned()),
                department_id: None,
                level_id: "level-1".to_owned(),
                is_ceo: false,
            }],
            managers: vec![crate::port::WorkerManager {
                id: "manager-1".to_owned(),
                name: "Grace Hopper".to_owned(),
            }],
        }
    }

    fn worker_fields() -> WorkerFields {
        WorkerFields {
            legal_name: "Ada Lovelace".to_owned(),
            country_code: "TH".to_owned(),
            branch_id: "branch-1".to_owned(),
            job_title: "Builder".to_owned(),
            employment_type: "salaried".to_owned(),
            start_date: "2026-01-05".to_owned(),
            currency: "THB".to_owned(),
            ..WorkerFields::default()
        }
    }

    #[test]
    fn worker_rows_actions_and_readiness_follow_flags() {
        let accounts = WorkerAccountsPage {
            company_id: "company-1".to_owned(),
            items: vec![WorkerAccount {
                id: "account-1".to_owned(),
                name: "Ada".to_owned(),
                email: "ada@example.com".to_owned(),
            }],
        };
        assert_eq!(worker_account_rows(&accounts)[0].sub, "ada@example.com");
        assert_eq!(
            pick_worker_account(&accounts, "account-1"),
            Pick::Show("account-1".to_owned())
        );
        assert_eq!(
            pick_worker_account(&accounts, "gone"),
            Pick::Missing("gone".to_owned())
        );
        let people = WorkerPeoplePage {
            company_id: "company-1".to_owned(),
            items: vec![WorkerPersonOption {
                id: "person-1".to_owned(),
                legal_name: "Ada Lovelace".to_owned(),
                version: 2,
                engagement_id: "engagement-1".to_owned(),
                engagement_version: 3,
            }],
        };
        assert!(worker_person_rows(&people)[0].sub.contains("engagement-1"));
        assert_eq!(
            pick_worker_person(&people, "person-1"),
            Pick::Show("person-1".to_owned())
        );
        let view = worker_view();
        assert_eq!(
            worker_actions(&view),
            vec![
                "create-worker",
                "link-worker",
                "preview-placement",
                "cancel-placement"
            ]
        );
        assert_eq!(
            worker_action_label("create-worker"),
            "Prepare employee profile"
        );
        let mut denied = worker_view();
        denied.available = false;
        denied.can_prepare = false;
        denied.can_link = false;
        denied.can_preview_placement = false;
        denied.can_submit_placement = false;
        denied.can_cancel_placement = false;
        assert!(worker_actions(&denied).is_empty());
        assert!(worker_readiness_text("ready").contains("ready for Projects"));
        assert_eq!(
            worker_readiness_text("mystery"),
            "Review the current worker status."
        );
    }

    #[test]
    fn create_worker_draft_builds_from_reviewed_account() {
        let key = prepare_worker_key("0123456789abcdef0123456789abcdef");
        let draft = create_worker_draft(&worker_view(), &worker_fields(), &key).expect("draft");
        assert_eq!(draft.mode, "create");
        assert_eq!(draft.expected_version, 0);
        let profile = draft.input.expect("profile");
        assert_eq!(profile.email, "ada@example.com");
        assert_eq!(profile.worker_type, "employee");
        assert_eq!(profile.preferred_name, None);
        let mut no_account = worker_view();
        no_account.account = None;
        assert_eq!(
            create_worker_draft(&no_account, &worker_fields(), &key).expect_err("account"),
            "Explicitly review the selected Company account first."
        );
        let mut denied = worker_view();
        denied.can_prepare = false;
        assert!(create_worker_draft(&denied, &worker_fields(), &key).is_err());
        let mut bad_branch = worker_fields();
        bad_branch.branch_id = "branch-9".to_owned();
        assert!(create_worker_draft(&worker_view(), &bad_branch, &key).is_err());
        let mut bad_terms = worker_fields();
        bad_terms.employment_type = "volunteer".to_owned();
        assert_eq!(
            create_worker_draft(&worker_view(), &bad_terms, &key).expect_err("terms"),
            "Choose actual employment terms and currency."
        );
        let mut bad_date = worker_fields();
        bad_date.start_date = "2026-02-30".to_owned();
        assert!(create_worker_draft(&worker_view(), &bad_date, &key).is_err());
        let mut bad_department = worker_fields();
        bad_department.department_id = "department-9".to_owned();
        assert!(create_worker_draft(&worker_view(), &bad_department, &key).is_err());
    }

    #[test]
    fn link_placement_and_cancel_drafts_follow_view() {
        let link_key = link_worker_key("0123456789abcdef0123456789abcdef");
        let link = link_worker_draft(&worker_view(), "Original profile.", &link_key).expect("link");
        assert_eq!(link.person_id.as_deref(), Some("person-1"));
        assert_eq!(link.expected_version, 2);
        assert_eq!(link.expected_engagement_version, Some(3));
        assert!(link_worker_draft(&worker_view(), "no", &link_key).is_err());
        let mut denied = worker_view();
        denied.can_link = false;
        assert!(link_worker_draft(&denied, "Original profile.", &link_key).is_err());
        let draft = placement_draft(
            &worker_view(),
            "position-1",
            "manager-1",
            1_768_435_200_000,
            "Asia/Bangkok",
            "Start the placement.",
        )
        .expect("placement");
        assert_eq!(draft.token, None);
        assert_eq!(draft.expected_version, 0);
        assert!(
            placement_draft(
                &worker_view(),
                "position-9",
                "",
                1,
                "",
                "Start the placement."
            )
            .is_err()
        );
        assert!(
            placement_draft(
                &worker_view(),
                "position-1",
                "",
                0,
                "",
                "Start the placement."
            )
            .is_err()
        );
        let token = "b".repeat(64);
        let ready = PlacementPreview {
            token: token.clone(),
            ready: true,
            blockers: Vec::new(),
        };
        let submit = submit_placement_draft(&worker_view(), &ready, &draft).expect("submit");
        assert_eq!(submit.token.as_deref(), Some(token.as_str()));
        let blocked = PlacementPreview {
            token: token.clone(),
            ready: false,
            blockers: vec!["Assign a manager.".to_owned()],
        };
        assert!(submit_placement_draft(&worker_view(), &blocked, &draft).is_err());
        let mut no_submit = worker_view();
        no_submit.can_submit_placement = false;
        assert!(submit_placement_draft(&no_submit, &ready, &draft).is_err());
        let cancel_key = cancel_worker_key("0123456789abcdef0123456789abcdef", 2);
        let cancel = cancel_worker_draft(&worker_view(), &cancel_key).expect("cancel");
        assert_eq!(cancel.case_id, "case-1");
        assert_eq!(cancel.expected_version, 2);
        let mut no_placement = worker_view();
        no_placement.placement = None;
        assert!(cancel_worker_draft(&no_placement, &cancel_key).is_err());
    }

    fn project_task(id: &str, state: &str, due_at: Option<i64>) -> ProjectTask {
        ProjectTask {
            id: id.to_owned(),
            title: "Pour slab".to_owned(),
            description: "Site build".to_owned(),
            creator_user_id: "user-1".to_owned(),
            assignee_user_id: "user-2".to_owned(),
            due_at,
            project_id: Some("project-1".to_owned()),
            state: state.to_owned(),
            version: 1,
            created_at: 1_768_435_200_000,
            updated_at: 1_768_435_200_000,
        }
    }

    #[test]
    fn project_task_rows_labels_and_pick() {
        let page = ProjectTaskPage {
            items: vec![
                project_task("task-1", "ready", Some(1_768_867_200_000)),
                project_task("task-2", "in_progress", None),
            ],
        };
        let rows = project_task_rows(&page);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "task-1");
        assert_eq!(rows[0].title, "Pour slab");
        assert_eq!(rows[0].sub, "Ready · user-2 · 2026-01-20");
        assert_eq!(rows[1].sub, "In progress · user-2");
        assert_eq!(
            pick_project_task(&page, "task-2"),
            Pick::Show("task-2".to_owned())
        );
        assert_eq!(
            pick_project_task(&page, "gone"),
            Pick::Missing("gone".to_owned())
        );
        assert!(find_project_task(&page, "task-1").is_some());
        assert!(find_project_task(&page, "gone").is_none());
        let empty = ProjectTaskPage { items: Vec::new() };
        assert!(project_task_rows(&empty).is_empty());
        assert_eq!(
            pick_project_task(&empty, "task-1"),
            Pick::Missing("task-1".to_owned())
        );
        assert_eq!(project_task_state_label("start_approval"), "Start approval");
        assert_eq!(
            project_task_state_label("completion_approval"),
            "Completion approval"
        );
        assert_eq!(project_task_state_label("cancelled"), "Cancelled");
        assert_eq!(project_task_state_label("mystery"), "Task");
    }

    #[test]
    fn create_project_task_draft_builds_and_rejects_locally() {
        let key = create_project_task_key("0123456789abcdef0123456789abcdef");
        assert_eq!(key, "proj-task-new-0123456789abcdef0123456789abcdef");
        let draft = create_project_task_draft(
            "project-1",
            "  Pour slab ",
            " Site build ",
            "user-2",
            "2026-01-20",
            "",
            "",
            &key,
        )
        .expect("draft");
        assert_eq!(draft.project_id, "project-1");
        assert_eq!(draft.assignee_user_id, "user-2");
        assert_eq!(draft.due_at.as_deref(), Some("2026-01-20T00:00:00Z"));
        assert_eq!(draft.key, key);
        let no_due = create_project_task_draft("project-1", "Pour slab", "", "user-2", "  ", "", "", &key)
            .expect("due optional");
        assert_eq!(no_due.due_at, None);
        assert_eq!(
            create_project_task_draft("project-1", " x ", "", "user-2", "", "", "", &key)
                .expect_err("short title"),
            "Enter a title of 2 to 200 characters."
        );
        assert_eq!(
            create_project_task_draft("project-1", "Pour slab", "", "", "", "", "", &key)
                .expect_err("missing assignee"),
            "Choose an assignee from the project members."
        );
        assert_eq!(
            create_project_task_draft("project-1", "Pour slab", "", "user-2", "2026-02-30", "", "", &key)
                .expect_err("bad due"),
            "Enter a valid due date."
        );
        assert_eq!(
            create_project_task_draft("", "Pour slab", "", "user-2", "", "", "", &key)
                .expect_err("missing project"),
            "Reload the project and try again."
        );
        assert_eq!(
            create_project_task_draft("project-1", "Pour slab", "", "user-2", "", "", "", "short")
                .expect_err("bad key"),
            "Reload the project tasks and try again."
        );
        assert_eq!(
            create_project_task_draft(
                "project-1",
                "Pour slab",
                &"x".repeat(10_001),
                "user-2",
                "",
                "",
                "",
                &key,
            )
            .expect_err("long description"),
            "Review the task details."
        );
        let reviewed = create_project_task_draft(
            "project-1",
            "Pour slab",
            "",
            "user-2",
            "2026-01-20",
            "user-3, user-4",
            "user-3",
            &key,
        )
        .expect("reviewed draft");
        assert_eq!(reviewed.start_approvers, vec!["user-3", "user-4"]);
        assert_eq!(reviewed.completion_approvers, vec!["user-3"]);
        assert_eq!(
            create_project_task_draft(
                "project-1",
                "Pour slab",
                "",
                "user-2",
                "",
                "user-3",
                "",
                &key,
            )
            .expect_err("approvers need due"),
            "Set a due date for work that requires approval."
        );
        assert_eq!(
            create_project_task_draft(
                "project-1",
                "Pour slab",
                "",
                "user-2",
                "2026-01-20",
                "user-2",
                "",
                &key,
            )
            .expect_err("assignee approver"),
            "Approvers cannot include the assignee."
        );
        let many = (1..=21)
            .map(|n| format!("user-{n}"))
            .collect::<Vec<String>>()
            .join(",");
        assert_eq!(
            create_project_task_draft(
                "project-1",
                "Pour slab",
                "",
                "user-2",
                "2026-01-20",
                &many,
                "",
                &key,
            )
            .expect_err("too many approvers"),
            "Use at most twenty approvers for one task phase."
        );
    }

    #[test]
    fn task_approval_lines_follow_legacy_rules() {
        let plain = task_detail(&["complete"]);
        assert!(!task_approval_visible(&plain));
        assert_eq!(approval_state_line(&plain), None);
        let mut reviewed = task_detail(&["approve"]);
        reviewed.approval_state = "pending".to_owned();
        reviewed.approval_phase = Some("start".to_owned());
        reviewed.approval_steps = vec![
            crate::port::ProjectTaskApprovalStep {
                id: "approval-1-0".to_owned(),
                ordinal: 0,
                approver_user_id: "user-3".to_owned(),
                approver_name: Some("Bee".to_owned()),
                authority: "named".to_owned(),
                state: "approved".to_owned(),
                required_role: None,
                stage: None,
                route_snapshot_json: Some(
                    r#"{"departmentPolicyVersion":2,"departmentPolicyId":"dept-1","selector":{"kind":"position"},"rerouted":true}"#
                        .to_owned(),
                ),
                decided_at: Some(1_769_000_000_000),
                decision: Some(crate::port::ProjectTaskApprovalDecision {
                    action: "override".to_owned(),
                    actor_user_id: "user-5".to_owned(),
                    actor_name: Some("Cid".to_owned()),
                    reason: "Covered for Bee".to_owned(),
                    created_at: 1_769_000_000_000,
                }),
            },
            crate::port::ProjectTaskApprovalStep {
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
        ];
        assert!(task_approval_visible(&reviewed));
        assert_eq!(
            approval_state_line(&reviewed).as_deref(),
            Some("pending \u{b7} start approval")
        );
        assert_eq!(
            approval_step_line(&reviewed.approval_steps[0]),
            "Bee \u{b7} Named approver \u{b7} approved \u{b7} Department flow v2 \u{b7} position \u{b7} approver changed"
        );
        assert_eq!(
            approval_step_decision_line(&reviewed.approval_steps[0]).as_deref(),
            Some(
                "Decision on behalf of assigned approver by Cid at 2026-01-21: Covered for Bee"
            )
        );
        assert_eq!(
            approval_step_line(&reviewed.approval_steps[1]),
            "user-9 \u{b7} HR \u{b7} pending"
        );
        assert_eq!(approval_step_decision_line(&reviewed.approval_steps[1]), None);
        assert_eq!(
            approval_step_source(Some(
                r#"{"appointmentKind":"hr","appointedPersonId":"user-5"}"#
            ))
            .as_deref(),
            Some("Appointed HR reviewer")
        );
        assert_eq!(
            approval_step_source(Some(
                r#"{"appointmentKind":"hr","appointedPersonId":null}"#
            ))
            .as_deref(),
            Some("HR role")
        );
        assert_eq!(approval_step_source(Some("not json")), None);
        assert_eq!(approval_step_source(None), None);
        let mut rerouted = reviewed.approval_steps[1].clone();
        rerouted.decision = Some(crate::port::ProjectTaskApprovalDecision {
            action: "reroute".to_owned(),
            actor_user_id: "user-6".to_owned(),
            actor_name: None,
            reason: String::new(),
            created_at: 1_769_000_000_000,
        });
        assert_eq!(
            approval_step_decision_line(&rerouted).as_deref(),
            Some("Approver changed by user-6 at 2026-01-21: No additional note")
        );
        let mut dept = reviewed.approval_steps[1].clone();
        dept.authority = "department".to_owned();
        dept.stage = Some("department_approval".to_owned());
        assert_eq!(
            approval_step_line(&dept),
            "user-9 \u{b7} Department approver \u{b7} pending"
        );
    }

    #[test]
    fn pending_approver_actions_and_readback_follow_actual_step() {
        let mut reviewed = task_detail(&["approve", "reject", "complete"]);
        reviewed.can_decide = true;
        reviewed.approval_state = "pending".to_owned();
        reviewed.approval_phase = Some("start".to_owned());
        reviewed.approval_steps = vec![
            crate::port::ProjectTaskApprovalStep {
                id: "approval-1-0".to_owned(),
                ordinal: 0,
                approver_user_id: "user-3".to_owned(),
                approver_name: Some("Bee".to_owned()),
                authority: "named".to_owned(),
                state: "approved".to_owned(),
                required_role: None,
                stage: None,
                route_snapshot_json: None,
                decided_at: Some(1_769_000_000_000),
                decision: Some(crate::port::ProjectTaskApprovalDecision {
                    action: "approve".to_owned(),
                    actor_user_id: "user-3".to_owned(),
                    actor_name: Some("Bee".to_owned()),
                    reason: "Looks good".to_owned(),
                    created_at: 1_769_000_000_000,
                }),
            },
            crate::port::ProjectTaskApprovalStep {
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
            crate::port::ProjectTaskApprovalStep {
                id: "approval-1-2".to_owned(),
                ordinal: 2,
                approver_user_id: "user-7".to_owned(),
                approver_name: Some("Dee".to_owned()),
                authority: "named".to_owned(),
                state: "pending".to_owned(),
                required_role: None,
                stage: None,
                route_snapshot_json: None,
                decided_at: None,
                decision: None,
            },
        ];
        assert_eq!(
            current_approval_step(&reviewed).map(|step| step.id.as_str()),
            Some("approval-1-1")
        );
        assert_eq!(
            pending_approval_step(&reviewed).map(|step| step.ordinal),
            Some(1)
        );
        assert_eq!(pending_approval_actions(&reviewed), vec!["approve", "reject"]);
        assert_eq!(
            task_transition_actions(&reviewed),
            vec!["complete", "approve", "reject"]
        );
        assert_eq!(
            approval_current_line(&reviewed).as_deref(),
            Some("Your decision is pending: user-9 \u{b7} HR \u{b7} pending")
        );
        let approve_draft = transition_task_draft(
            &reviewed,
            "approve",
            "Checked",
            "proj-task-move-nonce1234-v3",
        )
        .expect("pending approve draft");
        assert_eq!(approve_draft.expected_version, reviewed.task.version);
        assert_eq!(approve_draft.key, "proj-task-move-nonce1234-v3");
        let mut waiting = reviewed.clone();
        waiting.can_decide = false;
        assert!(pending_approval_step(&waiting).is_none());
        assert!(pending_approval_actions(&waiting).is_empty());
        assert_eq!(task_transition_actions(&waiting), vec!["complete"]);
        assert_eq!(
            approval_current_line(&waiting).as_deref(),
            Some("Current step: user-9 \u{b7} HR \u{b7} pending")
        );
        assert!(
            transition_task_draft(
                &waiting,
                "approve",
                "Checked",
                "proj-task-move-nonce1234-v3"
            )
            .is_err()
        );
        let mut decided = reviewed.clone();
        decided.approval_state = "approved".to_owned();
        assert!(current_approval_step(&decided).is_none());
        assert!(pending_approval_step(&decided).is_none());
        let receipt = crate::port::ProjectTaskReceipt {
            id: "task-1".to_owned(),
            version: reviewed.task.version,
            state: reviewed.task.state.clone(),
        };
        assert_eq!(
            approval_readback_line(&receipt, &reviewed).as_deref(),
            Some(
                "Latest approval: pending \u{b7} start approval \u{b7} Next: user-9 \u{b7} HR \u{b7} pending"
            )
        );
        let mut final_detail = reviewed.clone();
        final_detail.can_decide = false;
        final_detail.approval_state = "approved".to_owned();
        final_detail.approval_steps = vec![reviewed.approval_steps[0].clone()];
        assert_eq!(
            approval_readback_line(&receipt, &final_detail).as_deref(),
            Some("Latest approval: approved \u{b7} start approval")
        );
        let mut stale = reviewed.clone();
        stale.task.version += 1;
        assert_eq!(approval_readback_line(&receipt, &stale), None);
        let mut moved = reviewed.clone();
        moved.task.state = "ready".to_owned();
        assert_eq!(approval_readback_line(&receipt, &moved), None);
        let mut foreign = reviewed.clone();
        foreign.task.id = "task-2".to_owned();
        assert_eq!(approval_readback_line(&receipt, &foreign), None);
    }

    #[test]
    fn assignee_readback_line_confirms_only_the_saved_assignee() {
        let detail = task_detail(&["edit"]);
        assert_eq!(
            assignee_readback_line("task-1", 3, "in_progress", "user-2", &detail).as_deref(),
            Some("Assignee: user-2")
        );
        assert_eq!(
            assignee_readback_line("task-1", 3, "in_progress", "user-1", &detail),
            None
        );
        let mut stale = task_detail(&["edit"]);
        stale.task.version = 4;
        assert_eq!(
            assignee_readback_line("task-1", 3, "in_progress", "user-2", &stale),
            None
        );
        let mut moved = task_detail(&["edit"]);
        moved.task.state = "ready".to_owned();
        assert_eq!(
            assignee_readback_line("task-1", 3, "in_progress", "user-2", &moved),
            None
        );
        let mut foreign = task_detail(&["edit"]);
        foreign.task.id = "task-2".to_owned();
        assert_eq!(
            assignee_readback_line("task-1", 3, "in_progress", "user-2", &foreign),
            None
        );
        assert_eq!(
            assignee_readback_line("", 3, "in_progress", "user-2", &detail),
            None
        );
        assert_eq!(
            assignee_readback_line("task-1", 3, "in_progress", "", &detail),
            None
        );
    }

    #[test]
    fn task_close_readback_line_confirms_only_persisted_close_under_parent_milestone() {
        let mut detail = task_detail(&["complete"]);
        detail.task.state = "completed".to_owned();
        detail.task.version = 4;
        let receipt = ProjectTaskReceipt {
            id: "task-1".to_owned(),
            version: 4,
            state: "completed".to_owned(),
        };
        let mut graph = ProjectGraph {
            project: proj("active", 1),
            packages: vec![GraphPackage {
                milestone: mile("in_progress", 2),
                wbs: "1".to_owned(),
                depth: 0,
                tasks: Vec::new(),
                approved_minutes: 0,
                cost_by_currency: Vec::new(),
            }],
            tasks: vec![
                gtask("task-1", 4, Some("milestone-1"), Some(1)),
                gtask("task-2", 4, None, None),
            ],
            actuals: Vec::new(),
            edges: Vec::new(),
            unassigned_tasks: Vec::new(),
            can_read_costs: false,
            is_project_owner: true,
            totals: crate::port::GraphTotals {
                approved_minutes: 0,
                cost_by_currency: Vec::new(),
            },
        };
        graph.tasks[0].state = "completed".to_owned();
        graph.tasks[1].state = "completed".to_owned();
        assert_eq!(
            task_close_readback_line(&receipt, &detail, &graph).as_deref(),
            Some(
                "Task task-1 persisted as Completed (version 4) under milestone milestone-1: in_progress."
            )
        );
        let mut unassigned_detail = detail.clone();
        unassigned_detail.task.id = "task-2".to_owned();
        let unassigned_receipt = ProjectTaskReceipt {
            id: "task-2".to_owned(),
            version: 4,
            state: "completed".to_owned(),
        };
        assert_eq!(
            task_close_readback_line(&unassigned_receipt, &unassigned_detail, &graph).as_deref(),
            Some("Task task-2 persisted as Completed (version 4) with no parent milestone.")
        );
        let mut stale = detail.clone();
        stale.task.version = 3;
        assert_eq!(task_close_readback_line(&receipt, &stale, &graph), None);
        let mut moved_detail = detail.clone();
        moved_detail.task.state = "ready".to_owned();
        assert_eq!(
            task_close_readback_line(&receipt, &moved_detail, &graph),
            None
        );
        let mut moved_graph = graph.clone();
        moved_graph.tasks[0] = gtask("task-1", 4, Some("milestone-1"), None);
        moved_graph.tasks[0].state = "completed".to_owned();
        assert_eq!(
            task_close_readback_line(&receipt, &detail, &moved_graph),
            None
        );
        let mut foreign_graph = graph.clone();
        foreign_graph.project.id = "project-2".to_owned();
        assert_eq!(
            task_close_readback_line(&receipt, &detail, &foreign_graph),
            None
        );
        let mut bad_parent_graph = graph.clone();
        bad_parent_graph.packages[0].milestone.state = "paused".to_owned();
        assert_eq!(
            task_close_readback_line(&receipt, &detail, &bad_parent_graph),
            None
        );
    }

    #[test]
    fn work_log_totals_line_confirms_only_the_recorded_approval() {
        let before = log("submitted", 1, false, true);
        let receipt = DecideReceipt {
            id: "log-1".to_owned(),
            version: 2,
            state: "approved".to_owned(),
        };
        let after = log("approved", 2, false, true);
        let mut graph = ProjectGraph {
            project: proj("active", 1),
            packages: Vec::new(),
            tasks: Vec::new(),
            actuals: Vec::new(),
            edges: Vec::new(),
            unassigned_tasks: Vec::new(),
            can_read_costs: false,
            is_project_owner: true,
            totals: crate::port::GraphTotals {
                approved_minutes: 480,
                cost_by_currency: Vec::new(),
            },
        };
        assert_eq!(
            work_log_totals_line("project-1", &before, &receipt, &after, &graph).as_deref(),
            Some("Recorded project totals: 480 approved minutes")
        );
        graph.can_read_costs = true;
        graph.totals.cost_by_currency = vec![("THB".to_owned(), 7501)];
        assert_eq!(
            work_log_totals_line("project-1", &before, &receipt, &after, &graph).as_deref(),
            Some("Recorded project totals: 480 approved minutes \u{b7} THB 7501")
        );
        graph.can_read_costs = false;
        graph.totals.cost_by_currency = Vec::new();
        let rejected = DecideReceipt {
            id: "log-1".to_owned(),
            version: 2,
            state: "rejected".to_owned(),
        };
        assert_eq!(
            work_log_totals_line(
                "project-1",
                &before,
                &rejected,
                &log("rejected", 2, false, true),
                &graph
            ),
            None
        );
        let mut stale = after.clone();
        stale.version = 3;
        assert_eq!(
            work_log_totals_line("project-1", &before, &receipt, &stale, &graph),
            None
        );
        let mut moved = after.clone();
        moved.state = "submitted".to_owned();
        assert_eq!(
            work_log_totals_line("project-1", &before, &receipt, &moved, &graph),
            None
        );
        let mut foreign = after.clone();
        foreign.id = "log-2".to_owned();
        assert_eq!(
            work_log_totals_line("project-1", &before, &receipt, &foreign, &graph),
            None
        );
        let mut other_project = after.clone();
        other_project.project_id = "project-2".to_owned();
        assert_eq!(
            work_log_totals_line("project-1", &before, &receipt, &other_project, &graph),
            None
        );
        let mut changed = after.clone();
        changed.minutes = 360;
        assert_eq!(
            work_log_totals_line("project-1", &before, &receipt, &changed, &graph),
            None
        );
        let mut foreign_graph = graph.clone();
        foreign_graph.project.id = "project-2".to_owned();
        assert_eq!(
            work_log_totals_line("project-1", &before, &receipt, &after, &foreign_graph),
            None
        );
        assert_eq!(
            work_log_totals_line("", &before, &receipt, &after, &graph),
            None
        );
    }

    fn task_detail(sample_permitted: &[&str]) -> ProjectTaskDetail {
        ProjectTaskDetail {
            task: ProjectTask {
                id: "task-1".to_owned(),
                title: "Pour slab".to_owned(),
                description: "Site build".to_owned(),
                creator_user_id: "user-1".to_owned(),
                assignee_user_id: "user-2".to_owned(),
                due_at: None,
                project_id: Some("project-1".to_owned()),
                state: "in_progress".to_owned(),
                version: 3,
                created_at: 1,
                updated_at: 1,
            },
            permitted_actions: sample_permitted.iter().map(|seen| seen.to_string()).collect(),
            blocked_reason: None,
            can_decide: false,
            approval_state: "not_required".to_owned(),
            approval_phase: None,
            approval_blocked_reason: None,
            approval_steps: Vec::new(),
            has_start_approvers: false,
            has_completion_approvers: false,
            start_approvers: Vec::new(),
            completion_approvers: Vec::new(),
            active_delegation: None,
            options: TaskCreationOptions {
                people: vec![
                    TaskCreationPersonOption {
                        user_id: "user-1".to_owned(),
                        legal_name: "Ada Lovelace".to_owned(),
                        department_id: None,
                        level_id: None,
                        level_name: None,
                    },
                    TaskCreationPersonOption {
                        user_id: "user-2".to_owned(),
                        legal_name: "Grace Hopper".to_owned(),
                        department_id: None,
                        level_id: None,
                        level_name: None,
                    },
                    TaskCreationPersonOption {
                        user_id: "user-3".to_owned(),
                        legal_name: "Outside Staff".to_owned(),
                        department_id: None,
                        level_id: None,
                        level_name: None,
                    },
                ],
                levels: Vec::new(),
                departments: Vec::new(),
            },
        }
    }

    #[test]
    fn task_detail_actions_follow_server_permitted_only() {
        let detail = task_detail(&["reject", "complete", "edit", "delegate"]);
        assert_eq!(task_transition_actions(&detail), vec!["complete"]);
        assert!(task_can_update(&detail));
        assert!(!task_can_revise(&detail));
        assert!(task_can_delegate(&detail));
        assert_eq!(task_action_label("save-progress"), "Save progress");
        assert_eq!(task_action_label("explode"), "Task action");
        let revisable = task_detail(&["revise", "delegate"]);
        assert!(task_can_revise(&revisable));
        assert!(!task_can_update(&revisable));
        let draft = ProjectTaskDetail {
            task: ProjectTask {
                state: "draft".to_owned(),
                ..task_detail(&["edit", "revise"]).task
            },
            ..task_detail(&["edit", "revise"])
        };
        assert!(task_can_update(&draft));
        assert!(!task_can_revise(&draft));
        let reviewed = ProjectTaskDetail {
            can_decide: true,
            approval_state: "pending".to_owned(),
            approval_phase: Some("completion".to_owned()),
            approval_steps: vec![crate::port::ProjectTaskApprovalStep {
                id: "approval-1-0".to_owned(),
                ordinal: 0,
                approver_user_id: "user-3".to_owned(),
                approver_name: None,
                authority: "named".to_owned(),
                state: "pending".to_owned(),
                required_role: None,
                stage: None,
                route_snapshot_json: None,
                decided_at: None,
                decision: None,
            }],
            has_completion_approvers: true,
            completion_approvers: vec!["user-3".to_owned()],
            ..task_detail(&["approve", "edit"])
        };
        assert_eq!(task_transition_actions(&reviewed), vec!["approve"]);
        assert!(task_can_update(&reviewed));
        assert!(!task_can_revise(&reviewed));
        let delegated = ProjectTaskDetail {
            active_delegation: Some(crate::port::ProjectTaskDelegation {
                id: "delegation-1".to_owned(),
                delegate_user_id: "user-3".to_owned(),
                expires_at: 1_769_000_000_000,
                version: 2,
            }),
            ..task_detail(&["delegate"])
        };
        assert!(!task_can_delegate(&delegated));
        let row = project_task_detail_row(&detail);
        assert_eq!(row.id, "task-1");
        assert_eq!(row.title, "Pour slab");
    }

    #[test]
    fn task_drafts_validate_against_detail() {
        let detail = task_detail(&["edit", "complete", "cancel", "delegate"]);
        let update = update_task_draft(
            &detail,
            "Pour slab level two",
            "Site build",
            "user-2",
            "2026-02-01",
            "",
            "",
            &update_task_key("nonce1234", 3),
        )
        .expect("update draft");
        assert_eq!(update.task_id, "task-1");
        assert_eq!(update.project_id, "project-1");
        assert_eq!(update.expected_version, 3);
        assert!(update.due_at.expect("due").contains("2026-02-01"));
        assert_eq!(update_task_key("nonce1234", 3), "proj-task-save-nonce1234-v3");
        assert_eq!(
            revise_task_draft(
                &detail,
                "Pour slab level two",
                "",
                "user-2",
                "",
                "",
                "",
                "",
                "proj-task-revise-nonce1234-v3",
            )
            .expect_err("edit task is not revisable here"),
            "This task cannot be revised from here."
        );
        let revisable = task_detail(&["revise", "complete", "cancel", "delegate"]);
        let revise = revise_task_draft(
            &revisable,
            "Pour slab level two",
            "Site build",
            "user-2",
            "2026-02-01",
            "user-3",
            "",
            "Scope changed",
            &revise_task_key("nonce1234", 3),
        )
        .expect("revise draft");
        assert_eq!(revise.task_id, "task-1");
        assert_eq!(revise.project_id, "project-1");
        assert_eq!(revise.expected_version, 3);
        assert_eq!(revise.start_approvers, vec!["user-3"]);
        assert_eq!(revise.reason, "Scope changed");
        assert!(revise.due_at.expect("due").contains("2026-02-01"));
        assert_eq!(
            revise_task_draft(
                &revisable,
                "x",
                "",
                "user-2",
                "",
                "",
                "",
                "",
                "proj-task-revise-nonce1234-v3",
            )
            .expect_err("short title"),
            "Enter a title of 2 to 200 characters."
        );
        assert_eq!(
            revise_task_draft(
                &revisable,
                "Pour slab level two",
                "",
                "user-2",
                "2026-02-01",
                "user-3",
                "",
                "",
                "proj-task-revise-nonce1234-v3",
            )
            .expect_err("reviewed revise needs reason"),
            "Explain the material revision; approvals will restart."
        );
        let move_draft = transition_task_draft(
            &detail,
            "complete",
            "",
            &transition_task_key("nonce1234", 3),
        )
        .expect("complete draft");
        assert_eq!(move_draft.from_state, "in_progress");
        assert_eq!(
            transition_task_draft(&detail, "start", "", "proj-task-move-nonce1234-v3")
                .expect_err("unpermitted action"),
            "Choose an action available for this task."
        );
        assert_eq!(
            transition_task_draft(&detail, "cancel", "  ", "proj-task-move-nonce1234-v3")
                .expect_err("cancel needs note"),
            "Explain why the task is being cancelled."
        );
        let reviewed = ProjectTaskDetail {
            has_completion_approvers: true,
            completion_approvers: vec!["user-3".to_owned()],
            ..task_detail(&["revise", "complete"])
        };
        assert_eq!(
            transition_task_draft(&reviewed, "complete", "", "proj-task-move-nonce1234-v3")
                .expect_err("completion note required"),
            "Add a completion note for the reviewer."
        );
        assert_eq!(
            revise_task_draft(
                &reviewed,
                "Pour slab level two",
                "",
                "user-2",
                "2026-02-01",
                "",
                "",
                "Scope changed",
                "proj-task-revise-nonce1234-v3",
            )
            .expect_err("reviewed task must keep approvers"),
            "A reviewed task must keep at least one approval step."
        );
        let reviewed_revise = revise_task_draft(
            &reviewed,
            "Pour slab level two",
            "",
            "user-2",
            "2026-02-01",
            "",
            "user-3",
            "Scope changed",
            "proj-task-revise-nonce1234-v3",
        )
        .expect("reviewed revise draft");
        assert_eq!(reviewed_revise.completion_approvers, vec!["user-3"]);
        let reviewed_edit = ProjectTaskDetail {
            task: ProjectTask {
                state: "draft".to_owned(),
                ..reviewed.task.clone()
            },
            permitted_actions: vec!["edit".to_owned(), "submit".to_owned()],
            ..reviewed.clone()
        };
        assert!(task_can_update(&reviewed_edit));
        assert_eq!(
            update_task_draft(
                &reviewed_edit,
                "Pour slab level two",
                "",
                "user-2",
                "2026-02-01",
                "",
                "",
                "proj-task-save-nonce1234-v3",
            )
            .expect_err("reviewed draft must keep approvers"),
            "A reviewed task must keep at least one approval step."
        );
        let reviewed_update = update_task_draft(
            &reviewed_edit,
            "Pour slab level two",
            "",
            "user-2",
            "2026-02-01",
            "",
            "user-3",
            "proj-task-save-nonce1234-v3",
        )
        .expect("reviewed update draft");
        assert_eq!(reviewed_update.completion_approvers, vec!["user-3"]);
        let delegate = delegate_task_draft(
            &detail,
            "user-3",
            "2026-03-01",
            "Cover leave",
            &delegate_task_key("nonce1234", 3),
        )
        .expect("delegate draft");
        assert_eq!(delegate.delegate_user_id, "user-3");
        assert!(delegate.expires_at.contains("2026-03-01"));
        assert_eq!(
            delegate_task_draft(&detail, "user-3", "2026-03-01", "x", "proj-task-delegate-nonce1234-v3")
                .expect_err("short reason"),
            "Enter a reason of 3 to 2000 characters."
        );
        assert_eq!(
            revoke_task_draft(&detail, "Back from leave", "proj-task-revoke-nonce1234-v3")
                .expect_err("no active delegation"),
            "This task has no active delegation to revoke."
        );
        let delegated = ProjectTaskDetail {
            active_delegation: Some(crate::port::ProjectTaskDelegation {
                id: "delegation-1".to_owned(),
                delegate_user_id: "user-3".to_owned(),
                expires_at: 1_769_000_000_000,
                version: 2,
            }),
            ..task_detail(&["delegate"])
        };
        let revoke = revoke_task_draft(
            &delegated,
            "Back from leave",
            &revoke_task_key("nonce1234", 3),
        )
        .expect("revoke draft");
        assert_eq!(revoke.delegation_id, "delegation-1");
        assert_eq!(revise_task_key("nonce1234", 3), "proj-task-revise-nonce1234-v3");
        assert_eq!(transition_task_key("nonce1234", 3), "proj-task-move-nonce1234-v3");
    }

    #[test]
    fn task_evidence_bindable_and_draft_rules() {
        fn link(state: &str, link_state: &str) -> AttachmentLink {
            AttachmentLink {
                id: "link-1".to_owned(),
                source_id: Some("file-1".to_owned()),
                filename: "site.jpg".to_owned(),
                media_type: "image/jpeg".to_owned(),
                bytes: Some(4096),
                source_state: Some(state.to_owned()),
                link_state: link_state.to_owned(),
                caption: None,
                preview_available: true,
                created_at: 1,
                expires_at: 2,
                bound_at: None,
            }
        }
        fn set(state: &str, required: i64, links: Vec<AttachmentLink>) -> AttachmentSet {
            AttachmentSet {
                id: "set-9".to_owned(),
                target_type: "staff_task".to_owned(),
                target_id: "task-1".to_owned(),
                component_kind: "action".to_owned(),
                component_ref: Some("task:in_progress".to_owned()),
                purpose_key: "task_evidence".to_owned(),
                expected_target_version: 3,
                policy_version: 1,
                classification: "internal".to_owned(),
                required_count: required,
                max_files: 10,
                state: state.to_owned(),
                created_at: 1,
                updated_at: 1,
                links,
            }
        }
        let ready = set("draft", 1, vec![link("available", "draft")]);
        let scanning = set("draft", 1, vec![link("scanning", "draft")]);
        let withdrawn = set("draft", 0, vec![link("available", "withdrawn")]);
        let bound = set("bound", 1, vec![link("available", "bound")]);
        let short = set("draft", 2, vec![link("available", "draft")]);
        assert!(transition_binds_evidence("submit"));
        assert!(transition_binds_evidence("save-progress"));
        assert!(transition_binds_evidence("complete"));
        assert!(!transition_binds_evidence("start"));
        assert!(!transition_binds_evidence("approve"));
        assert!(!transition_binds_evidence("cancel"));
        assert!(evidence_bindable(&ready));
        assert_eq!(evidence_ready_count(&ready), 1);
        assert!(!evidence_bindable(&scanning));
        assert!(!evidence_bindable(&withdrawn));
        assert!(!evidence_bindable(&bound));
        assert!(!evidence_bindable(&short));
        assert!(evidence_pending(&[scanning.clone()]));
        assert!(evidence_pending(&[short.clone()]));
        assert!(!evidence_pending(&[ready.clone(), withdrawn.clone(), bound.clone()]));
        assert_eq!(
            evidence_options(&[ready.clone(), scanning.clone(), bound.clone()])
                .iter()
                .map(|found| found.id.clone())
                .collect::<Vec<String>>(),
            vec!["set-9".to_owned()]
        );
        let detail = task_detail(&["complete", "cancel"]);
        let key = transition_task_key("nonce1234", 3);
        let with_evidence = transition_task_draft_with_evidence(
            &detail,
            "complete",
            "",
            Some(&ready),
            &key,
        )
        .expect("complete with evidence draft");
        assert_eq!(with_evidence.attachment_set_id.as_deref(), Some("set-9"));
        assert_eq!(
            transition_task_draft_with_evidence(&detail, "cancel", "Stopped", Some(&ready), &key)
                .expect_err("evidence cannot bind cancel"),
            "Attach evidence only when submitting, saving progress, or completing the task."
        );
        assert_eq!(
            transition_task_draft_with_evidence(&detail, "complete", "", Some(&scanning), &key)
                .expect_err("scanning evidence cannot bind"),
            "Wait for every selected file to pass its security scan before changing the task."
        );
        let without = transition_task_draft_with_evidence(&detail, "complete", "", None, &key)
            .expect("complete without evidence draft");
        assert_eq!(without.attachment_set_id, None);
    }

    #[test]
    fn stale_port_completion_rejected_for_data_and_error() {
        let started = "acme:4;company-1";
        let switched = "acme:4;company-2";
        let loaded: Result<Vec<String>, ProjectsError> = Ok(vec!["old".to_owned()]);
        let refused: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Forbidden("old actor".to_owned()));
        assert!(matches!(
            stamp_guard(started, switched, loaded),
            Err(ProjectsError::Unavailable(_))
        ));
        assert!(matches!(
            stamp_guard(started, switched, refused),
            Err(ProjectsError::Unavailable(_))
        ));
        let fresh: Result<Vec<String>, ProjectsError> = Ok(vec!["new".to_owned()]);
        assert_eq!(
            stamp_guard(switched, switched, fresh).expect("same scope"),
            vec!["new".to_owned()]
        );
        let fresh_refused: Result<Vec<String>, ProjectsError> =
            Err(ProjectsError::Forbidden("new actor".to_owned()));
        assert!(matches!(
            stamp_guard(switched, switched, fresh_refused),
            Err(ProjectsError::Forbidden(_))
        ));
    }

    #[test]
    fn late_task_detail_discarded_after_scope_switch() {
        let started = "acme:4;company-1";
        let switched = "acme:4;company-2";
        let late: Result<Option<ProjectTaskDetail>, ProjectsError> =
            Ok(Some(task_detail(&["complete"])));
        assert!(matches!(
            stamp_guard(started, switched, late),
            Err(ProjectsError::Unavailable(_))
        ));
        let refused: Result<Option<ProjectTaskDetail>, ProjectsError> =
            Err(ProjectsError::Forbidden("old role".to_owned()));
        assert!(matches!(
            stamp_guard(started, switched, refused),
            Err(ProjectsError::Unavailable(_))
        ));
        let fresh: Result<Option<ProjectTaskDetail>, ProjectsError> =
            Ok(Some(task_detail(&["complete"])));
        let kept = stamp_guard(switched, switched, fresh).expect("same scope");
        assert_eq!(kept.map(|seen| seen.task.id), Some("task-1".to_owned()));
        let fresh_refused: Result<Option<ProjectTaskDetail>, ProjectsError> =
            Err(ProjectsError::Forbidden("no access".to_owned()));
        assert!(matches!(
            stamp_guard(switched, switched, fresh_refused),
            Err(ProjectsError::Forbidden(_))
        ));
    }

    #[test]
    fn work_role_choices_deny_stale_and_auto_launch_projects_audience() {
        let good = WorkRoleOption {
            assignment_id: "a1".to_owned(),
            assignment_version: 2,
            label: "Project manager".to_owned(),
            purchase_purpose: Some("projects".to_owned()),
        };
        let choices = WorkRoleChoices {
            company_id: "co-1".to_owned(),
            company_name: "Acme".to_owned(),
            revision: 7,
            selected_id: Some("a1".to_owned()),
            target: Some("/holdings/acme/projects-routines/projects".to_owned()),
            options: vec![
                good.clone(),
                WorkRoleOption {
                    assignment_id: "a2".to_owned(),
                    assignment_version: 1,
                    label: " ".to_owned(),
                    purchase_purpose: None,
                },
                WorkRoleOption {
                    assignment_id: "a3".to_owned(),
                    assignment_version: 0,
                    label: "Stale".to_owned(),
                    purchase_purpose: None,
                },
            ],
        };
        assert_eq!(work_role_visible(&choices, "co-1"), vec![good.clone()]);
        assert!(work_role_visible(&choices, "co-other").is_empty());
        assert!(work_role_pick_valid(&choices, "co-1", "a1", 2, 7));
        assert!(!work_role_pick_valid(&choices, "co-1", "a1", 1, 7));
        assert!(!work_role_pick_valid(&choices, "co-1", "a1", 2, 6));
        assert!(!work_role_pick_valid(&choices, "co-other", "a1", 2, 7));
        let denied: Result<WorkRoleChoices, ProjectsError> =
            Err(ProjectsError::Forbidden("no role".to_owned()));
        assert!(work_role_none_visible(Some(&denied), "co-1"));
        let missing: Result<WorkRoleChoices, ProjectsError> = Err(ProjectsError::NotFound);
        assert!(work_role_none_visible(Some(&missing), "co-1"));
        let signed_out: Result<WorkRoleChoices, ProjectsError> =
            Err(ProjectsError::Unauthorized);
        assert!(!work_role_none_visible(Some(&signed_out), "co-1"));
        let ready = Ok(choices.clone());
        assert!(!work_role_none_visible(Some(&ready), "co-1"));
        assert!(work_role_none_visible(Some(&ready), "co-other"));
        assert_eq!(
            work_role_auto_launch(&choices, None),
            Some(
                "/launch?companyId=co-1&next=%2Fholdings%2Facme%2Fprojects-routines%2Fprojects"
                    .to_owned()
            )
        );
        assert_eq!(work_role_auto_launch(&choices, Some("access-changed")), None);
        let no_target = WorkRoleChoices {
            target: None,
            ..choices.clone()
        };
        assert_eq!(work_role_auto_launch(&no_target, None), None);
        assert_eq!(
            work_role_choose_path("co-1", "/holdings/acme/projects", true),
            "/choose-work-role?companyId=co-1&next=%2Fholdings%2Facme%2Fprojects&notice=access-changed"
        );
        assert_eq!(work_role_launch_action(true), "/launch?app=projects");
        assert_eq!(work_role_launch_action(false), "/launch");
        assert!(work_role_choice_ok("co-1", "/holdings/acme/projects", "a1", 2, 7));
        assert!(!work_role_choice_ok("", "/x", "a1", 2, 7));
        assert!(!work_role_choice_ok("co-1", "/x", "a1", 0, 7));
        assert!(!work_role_choice_ok("co-1", "/x", "a1", 2, -1));
        assert!(!work_role_choice_ok(
            "co-1",
            &"x".repeat(2001),
            "a1",
            2,
            7
        ));
    }
}

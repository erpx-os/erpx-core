use std::sync::Arc;

use dioxus::prelude::*;

use serde_json::Value;

use crate::port::{
    AccessPreview, AccessSnapshot, AgentAssign, AgentDetail, AgentInvocation, AgentKind, AgentPage,
    AgentPool, AgentSession, AgentVersion, Assignment, AssignmentPage, Entry, EntryDetail,
    EntryPage, Fut, ItError, ItPort, SCOPE_KINDS, access_apply_key, agent_id_ok, agent_revoke_key,
    format_millis,
    new_account_change, new_grant_change, new_invite_change, new_role_change, new_role_edit_change,
    parse_local_millis,
    permission_available, revoke_key, revoke_reason_ok, role_delegable, role_editable,
};

use crate::ai_admin::{
    ai_admin, AiAdminPort, AiConnectionInput, AiDiscovery, AiDiscoveryInput, AiFut, AiOverview,
    AiSaveReceipt, AiSelectionInput, AiTestReceipt, AiVersionReceipt,
};
use crate::approvals::{
    ApprovalEvidence, ApprovalFut, ApprovalList, ApprovalPort, ApprovalQueue, RerouteInput,
    RerouteReceipt, blocked_count,
};
use crate::executive::{
    ExecutiveFut, ExecutiveLibrary, ExecutiveList, ExecutivePort, PreviewContextChoice, Recipient,
    ReportData, ReportView, SharePreview, ShareRequest,
};
use crate::notifications::{
    NotificationPort, Notifications, PushFut, PushPreferenceInput, PushSettings,
};
use crate::readiness::{
    Feature, PlatformHealth, Readiness, ReadinessPort, ReadinessSuite, RolloutReceipt,
    pending_gate_count,
};
use crate::directory::{
    DirCase, DirChange, DirConnection, DirConnectionInput, DirFut, DirJob, DirPreview,
    DirReceipt, DirRefresh, DirSaveReceipt, DirSubmit, DirTestReceipt, DirectoryData,
    DirectoryList, DirectoryPort, directory_grant,
};
use crate::gpo::{
    GpoFut, GpoOverview, GpoPolicyInput, GpoPort, GpoPreview, GpoReceipt, PoliciesList,
    policies_grant,
};
use crate::resources::{
    ResApply, ResFut, ResOperation, ResPackage, ResPreview, ResProvisioning, ResReceipt,
    ResourcesData, ResourcesList, ResourcesPort, resources_grant,
};
use crate::settings::{
    MappingProposal, SetFut, SetGroup, SetMapping, SetReceipt, SetRole, SettingsData,
    SettingsList, SettingsPort, settings_grant,
};
use crate::usage::{PlatformUsageList, UsageFut, UsageList, UsagePort, UsageReport};

const CSS: &str = concat!(include_str!("it.css"), include_str!("administration.css"));
const SIGN_IN_TEXT: &str = "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub tag: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a ItError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, ItError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

fn scope_key(port: &Arc<dyn ItPort>, slug: &str) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
        slug,
        port.readiness_scope_stamp(),
        port.approval_scope_stamp(),
        port.notification_scope_stamp(),
        port.executive_scope_stamp(),
        port.usage_scope_stamp(),
        port.directory_scope_stamp(),
        port.resources_scope_stamp(),
        port.settings_scope_stamp(),
        port.gpo_scope_stamp(),
        Arc::as_ptr(port) as *const () as usize,
    )
}

pub fn scoped<T, K: PartialEq>(
    came: &K,
    want: &K,
    outcome: Result<T, ItError>,
) -> Option<Result<T, ItError>> {
    if came == want {
        Some(outcome)
    } else {
        None
    }
}

pub fn scoped_record<T: Clone, K: PartialEq>(
    got: &Option<Option<(K, Result<Option<T>, ItError>)>>,
    want: &Option<K>,
) -> Option<Result<Option<T>, ItError>> {
    match (got, want) {
        (Some(Some((came, outcome))), Some(want)) => scoped(came, want, outcome.clone()),
        (Some(None), Some(_)) => None,
        (None, Some(_)) => None,
        _ => None,
    }
}

pub(crate) fn offline_text(error: &ItError) -> Option<String> {
    let message = match error {
        ItError::Unavailable(message) | ItError::Uncertain(message) => message,
        _ => return None,
    };
    if !raw_transport(message) {
        return None;
    }
    Some(match error {
        ItError::Uncertain(_) => {
            "This change may not have completed because the connection was lost. Reconnect, then review before trying again."
                .to_owned()
        }
        _ => "You appear to be offline. Reconnect, then try again.".to_owned(),
    })
}

fn raw_transport(message: &str) -> bool {
    let text = message.trim();
    text.is_empty()
        || text.contains("browser request failed")
        || text.contains("JsValue(")
        || text.contains("NetworkError")
        || text.contains("XMLHttpRequest")
}

pub fn error_line(error: &ItError) -> String {
    if let Some(text) = offline_text(error) {
        return text;
    }
    match error {
        ItError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        ItError::Denied(message) if !message.trim().is_empty() => message.clone(),
        ItError::Denied(_) => "Permission denied.".to_owned(),
        ItError::NotFound => "That record was not found.".to_owned(),
        ItError::Unavailable(message) => message.clone(),
        ItError::Invalid(message) => message.clone(),
        ItError::Conflict(message) => message.clone(),
        ItError::Uncertain(message) => message.clone(),
    }
}

pub fn retryable(error: &ItError) -> bool {
    matches!(
        error,
        ItError::Unauthorized | ItError::Unavailable(_) | ItError::Uncertain(_)
    )
}

pub fn write_uncertain(error: &ItError) -> bool {
    matches!(error, ItError::Uncertain(_) | ItError::Unavailable(_))
}

pub fn write_locked(error: &ItError) -> bool {
    write_uncertain(error) || matches!(error, ItError::Conflict(_))
}

pub fn revoke_blocked<T>(attempt: &Option<T>, failed: &Option<ItError>) -> bool {
    attempt.is_some() || failed.as_ref().is_some_and(write_locked)
}

pub fn state_line(active: bool) -> &'static str {
    if active { "active" } else { "inactive" }
}

pub fn entry_row(entry: &Entry) -> Row {
    Row {
        id: entry.id.clone(),
        title: entry.label.clone(),
        sub: join_bits(&[&entry.kind, &entry.status]),
        tag: if entry.sync.is_empty() {
            entry.account.clone()
        } else {
            entry.sync.clone()
        },
    }
}

pub fn assignment_row(assignment: &Assignment) -> Row {
    Row {
        id: assignment.id.clone(),
        title: assignment.role.clone(),
        sub: join_bits(&[&assignment.user_id, &assignment.scope_kind]),
        tag: state_line(assignment.active).to_owned(),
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

pub fn entry_rows(page: &EntryPage) -> Vec<Row> {
    page.items.iter().map(entry_row).collect()
}

pub fn assignment_rows(page: &AssignmentPage) -> Vec<Row> {
    page.items.iter().map(assignment_row).collect()
}

pub fn dir_connection_row(connection: &DirConnection) -> Row {
    Row {
        id: connection.id.clone(),
        title: connection.name.clone(),
        sub: join_bits(&[
            &connection.provider,
            &format!("version {}", connection.version),
        ]),
        tag: match connection.inventory_objects {
            Some(count) => format!("{count} objects"),
            None => "Not refreshed".to_owned(),
        },
    }
}

pub fn dir_job_row(job: &DirJob) -> Row {
    Row {
        id: job.id.clone(),
        title: job.status.clone(),
        sub: join_bits(&[&job.connection_id, &format!("version {}", job.version)]),
        tag: format_millis(job.created_at),
    }
}

pub fn dir_case_row(case: &DirCase) -> Row {
    Row {
        id: case.id.clone(),
        title: case.name.clone(),
        sub: case.kind.clone(),
        tag: format!("{} accounts", case.account_ids.len()),
    }
}

pub fn dir_connection_rows(data: &DirectoryData) -> Vec<Row> {
    data.connections.iter().map(dir_connection_row).collect()
}

pub fn dir_job_rows(data: &DirectoryData) -> Vec<Row> {
    data.jobs.iter().map(dir_job_row).collect()
}

pub fn dir_case_rows(data: &DirectoryData) -> Vec<Row> {
    data.cases.iter().map(dir_case_row).collect()
}

pub fn res_package_row(package: &ResPackage) -> Row {
    Row {
        id: package.id.clone(),
        title: package.package_id.clone(),
        sub: join_bits(&[
            &package.person_id,
            &package.source_kind,
            &format!("revision {}", package.package_revision),
        ]),
        tag: if package.active {
            "Active".to_owned()
        } else {
            "Ended".to_owned()
        },
    }
}

pub fn res_operation_row(operation: &ResOperation) -> Row {
    Row {
        id: operation.id.clone(),
        title: operation.status.clone(),
        sub: join_bits(&[
            &format!("version {}", operation.version),
            &format!("{} steps", operation.steps),
        ]),
        tag: format_millis(operation.created_at),
    }
}

pub fn res_package_rows(data: &ResourcesData) -> Vec<Row> {
    data.packages.iter().map(res_package_row).collect()
}

pub fn res_operation_rows(data: &ResourcesData) -> Vec<Row> {
    data.operations.iter().map(res_operation_row).collect()
}

pub fn set_mapping_row(mapping: &SetMapping) -> Row {
    Row {
        id: mapping.id.clone(),
        title: mapping.role_id.clone(),
        sub: join_bits(&[
            &mapping.group_id,
            &mapping.scope_kind,
            &format!("version {}", mapping.version),
        ]),
        tag: mapping.status.clone(),
    }
}

pub fn set_group_row(group: &SetGroup) -> Row {
    Row {
        id: format!("{}\u{1f}{}", group.connection_id, group.external_id),
        title: group.name.clone(),
        sub: join_bits(&[&group.connection_id, &group.external_id]),
        tag: if group.preview { "Preview group" } else { "Known group" }.to_owned(),
    }
}

pub fn set_role_row(role: &SetRole) -> Row {
    Row {
        id: role.id.clone(),
        title: role.name.clone(),
        sub: role.id.clone(),
        tag: match role.revision {
            Some(revision) => format!("Revision {revision}"),
            None => "No revision".to_owned(),
        },
    }
}

pub fn set_mapping_rows(data: &SettingsData) -> Vec<Row> {
    data.mappings.iter().map(set_mapping_row).collect()
}

pub fn set_group_rows(data: &SettingsData) -> Vec<Row> {
    data.groups.iter().map(set_group_row).collect()
}

pub fn set_role_rows(data: &SettingsData) -> Vec<Row> {
    data.roles.iter().map(set_role_row).collect()
}

pub fn find_entry<'a>(page: &'a EntryPage, id: &str) -> Option<&'a Entry> {
    page.items.iter().find(|entry| entry.id == id)
}

pub fn find_assignment<'a>(page: &'a AssignmentPage, id: &str) -> Option<&'a Assignment> {
    page.items.iter().find(|item| item.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_entry(page: &EntryPage, id: &str) -> Pick {
    match find_entry(page, id) {
        Some(entry) => Pick::Show(entry.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_assignment(page: &AssignmentPage, id: &str) -> Pick {
    match find_assignment(page, id) {
        Some(assignment) => Pick::Show(assignment.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Home,
    Entries,
    Assignments,
    Directory,
    Policies,
    Resources,
    Settings,
    Agents,
    AccessSetup,
    Approvals,
    AiProviders,
    Notifications,
    ExecutiveReports,
    Readiness,
    Usage,
}

impl Section {
    pub fn all() -> [Section; 15] {
        [
            Section::Home,
            Section::Entries,
            Section::Assignments,
            Section::Directory,
            Section::Policies,
            Section::Resources,
            Section::Settings,
            Section::Agents,
            Section::AccessSetup,
            Section::Approvals,
            Section::AiProviders,
            Section::Notifications,
            Section::ExecutiveReports,
            Section::Readiness,
            Section::Usage,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Section::Home => "Home",
            Section::Entries => "People & access",
            Section::Assignments => "Assignments",
            Section::Directory => "Directory",
            Section::Policies => "Policies",
            Section::Resources => "Resources",
            Section::Settings => "Access settings",
            Section::Agents => "Agents",
            Section::AccessSetup => "Access setup",
            Section::Approvals => "Approvals",
            Section::AiProviders => "AI providers",
            Section::Notifications => "Notifications",
            Section::ExecutiveReports => "Executive reports",
            Section::Readiness => "Readiness",
            Section::Usage => "Usage",
        }
    }
}

pub fn section_step(current: Section, forward: bool) -> Section {
    let all = Section::all();
    let at = all.iter().position(|item| *item == current).unwrap_or(0);
    let next = if forward {
        (at + 1) % all.len()
    } else if at == 0 {
        all.len() - 1
    } else {
        at - 1
    };
    all[next]
}

pub fn tab_id(section: Section) -> String {
    match section {
        Section::Home => "it-tab-home".to_owned(),
        Section::Entries => "it-tab-entries".to_owned(),
        Section::Assignments => "it-tab-assignments".to_owned(),
        Section::Directory => "it-tab-directory".to_owned(),
        Section::Policies => "it-tab-policies".to_owned(),
        Section::Resources => "it-tab-resources".to_owned(),
        Section::Settings => "it-tab-settings".to_owned(),
        Section::Agents => "it-tab-agents".to_owned(),
        Section::AccessSetup => "it-tab-access-setup".to_owned(),
        Section::Approvals => "it-tab-approvals".to_owned(),
        Section::AiProviders => "it-tab-ai-providers".to_owned(),
        Section::Notifications => "it-tab-notifications".to_owned(),
        Section::ExecutiveReports => "it-tab-executive-reports".to_owned(),
        Section::Readiness => "it-tab-readiness".to_owned(),
        Section::Usage => "it-tab-usage".to_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grant {
    Pending,
    Granted,
    Denied,
    Unknown,
}

fn grant_revoked(error: &ItError) -> bool {
    matches!(
        error,
        ItError::Unauthorized | ItError::Denied(_) | ItError::NotFound
    )
}

pub fn list_blocked(error: &ItError) -> bool {
    grant_revoked(error) || matches!(error, ItError::Unavailable(_))
}

fn probe_grant<T>(value: Option<&Result<T, ItError>>) -> Grant {
    match value {
        None => Grant::Pending,
        Some(Ok(_)) => Grant::Granted,
        Some(Err(error)) if grant_revoked(error) => Grant::Denied,
        Some(Err(_)) => Grant::Unknown,
    }
}

pub fn section_grant(
    section: Section,
    entries: Option<&Result<EntryPage, ItError>>,
    assignments: Option<&Result<AssignmentPage, ItError>>,
    agents: Option<&Result<AgentPage, ItError>>,
    snapshot: Option<&Result<AccessSnapshot, ItError>>,
) -> Grant {
    match section {
        Section::Entries => probe_grant(entries),
        Section::Assignments => probe_grant(assignments),
        Section::Agents => probe_grant(agents),
        Section::Approvals
        | Section::Directory
        | Section::Policies
        | Section::Resources
        | Section::Settings
        | Section::AiProviders
        | Section::Notifications
        | Section::ExecutiveReports
        | Section::Readiness
        | Section::Usage => Grant::Pending,
        Section::AccessSetup => match snapshot {
            Some(Ok(snap)) if snap.can_apply => Grant::Granted,
            Some(Ok(_)) => Grant::Denied,
            other => probe_grant(other),
        },
        Section::Home => {
            let ent = probe_grant(entries);
            let asg = probe_grant(assignments);
            if ent == Grant::Granted && asg == Grant::Granted {
                Grant::Granted
            } else if ent == Grant::Denied || asg == Grant::Denied {
                Grant::Denied
            } else if ent == Grant::Pending || asg == Grant::Pending {
                Grant::Pending
            } else {
                Grant::Unknown
            }
        }
    }
}

pub fn approval_grant(queue: Option<&Result<ApprovalQueue, ItError>>) -> Grant {
    probe_grant(queue)
}

pub fn ai_grant(overview: Option<&Result<AiOverview, ItError>>) -> Grant {
    probe_grant(overview)
}

pub fn notification_grant(settings: Option<&Result<PushSettings, ItError>>) -> Grant {
    probe_grant(settings)
}

pub fn executive_grant(library: Option<&Result<ExecutiveLibrary, ItError>>) -> Grant {
    probe_grant(library)
}

pub fn readiness_grant(readiness: Option<&Result<Readiness, ItError>>) -> Grant {
    probe_grant(readiness)
}

pub fn usage_grant(report: Option<&Result<UsageReport, ItError>>) -> Grant {
    probe_grant(report)
}

#[derive(Clone, Copy, Default)]
pub struct Probes<'a> {
    pub entries: Option<&'a Result<EntryPage, ItError>>,
    pub assignments: Option<&'a Result<AssignmentPage, ItError>>,
    pub agents: Option<&'a Result<AgentPage, ItError>>,
    pub snapshot: Option<&'a Result<AccessSnapshot, ItError>>,
    pub approvals: Option<&'a Result<ApprovalQueue, ItError>>,
    pub ai: Option<&'a Result<AiOverview, ItError>>,
    pub notif: Option<&'a Result<PushSettings, ItError>>,
    pub exec: Option<&'a Result<ExecutiveLibrary, ItError>>,
    pub directory: Option<&'a Result<DirectoryData, ItError>>,
    pub policies: Option<&'a Result<GpoOverview, ItError>>,
    pub resources: Option<&'a Result<ResourcesData, ItError>>,
    pub settings: Option<&'a Result<SettingsData, ItError>>,
    pub ready: Option<&'a Result<Readiness, ItError>>,
    pub usage_month: &'a str,
    pub usage: Option<&'a Result<UsageReport, ItError>>,
}

pub fn suite_grant(section: Section, probes: Probes) -> Grant {
    match section {
        Section::Approvals => approval_grant(probes.approvals),
        Section::AiProviders => ai_grant(probes.ai),
        Section::Notifications => notification_grant(probes.notif),
        Section::ExecutiveReports => executive_grant(probes.exec),
        Section::Directory => directory_grant(probes.directory),
        Section::Policies => policies_grant(probes.policies),
        Section::Resources => resources_grant(probes.resources),
        Section::Settings => settings_grant(probes.settings),
        Section::Readiness => readiness_grant(probes.ready),
        Section::Usage => {
            if probes.usage_month.is_empty() {
                Grant::Denied
            } else {
                usage_grant(probes.usage)
            }
        }
        _ => section_grant(
            section,
            probes.entries,
            probes.assignments,
            probes.agents,
            probes.snapshot,
        ),
    }
}

pub fn suite_open(probes: Probes) -> Vec<Section> {
    Section::all()
        .into_iter()
        .filter(|sec| {
            matches!(
                suite_grant(*sec, probes),
                Grant::Granted | Grant::Unknown
            )
        })
        .collect()
}

pub fn tile_open(grant: Grant) -> bool {
    grant != Grant::Denied
}

pub fn section_open(grant: Grant) -> bool {
    grant == Grant::Granted
}

pub fn section_retry(grant: Grant) -> bool {
    grant == Grant::Unknown
}

pub fn bangkok_month_at(secs: i64) -> String {
    let local = secs + 25_200;
    let days = local.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}")
}

#[cfg(not(target_arch = "wasm32"))]
fn bangkok_month_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    bangkok_month_at(secs)
}

async fn bangkok_month() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        match document::eval("Date.now()").join::<f64>().await {
            Ok(millis) if millis > 0.0 => bangkok_month_at((millis / 1000.0) as i64),
            _ => String::new(),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        bangkok_month_now()
    }
}

pub fn open_sections(
    entries: Option<&Result<EntryPage, ItError>>,
    assignments: Option<&Result<AssignmentPage, ItError>>,
    agents: Option<&Result<AgentPage, ItError>>,
    snapshot: Option<&Result<AccessSnapshot, ItError>>,
) -> Vec<Section> {
    Section::all()
        .into_iter()
        .filter(|sec| {
            matches!(
                section_grant(*sec, entries, assignments, agents, snapshot),
                Grant::Granted | Grant::Unknown
            )
        })
        .collect()
}

fn restore_section(open: &[Section], current: Section) -> Option<Section> {
    if open.contains(&current) {
        Some(current)
    } else {
        open.first().copied()
    }
}

fn step_in(list: &[Section], current: Section, forward: bool) -> Option<Section> {
    if list.is_empty() {
        return None;
    }
    match list.iter().position(|item| *item == current) {
        Some(at) => {
            let next = if forward {
                (at + 1) % list.len()
            } else if at == 0 {
                list.len() - 1
            } else {
                at - 1
            };
            Some(list[next])
        }
        None => Some(if forward {
            list[0]
        } else {
            list[list.len() - 1]
        }),
    }
}

pub fn entry_matches(entry: &Entry, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    [
        entry.id.as_str(),
        entry.label.as_str(),
        entry.kind.as_str(),
        entry.status.as_str(),
        entry.email.as_str(),
        entry.account.as_str(),
    ]
    .iter()
    .any(|field| field.to_lowercase().contains(&needle))
}

pub fn visible_entries<'a>(page: &'a EntryPage, query: &str) -> Vec<&'a Entry> {
    page.items
        .iter()
        .filter(|entry| entry_matches(entry, query))
        .collect()
}

pub fn agent_row(kind: AgentKind, page: &AgentPage, id: &str) -> Option<Row> {
    match kind {
        AgentKind::Version => page
            .versions
            .iter()
            .find(|row| row.id == id)
            .map(|row| Row {
                id: row.id.clone(),
                title: row.agent_name.clone(),
                sub: join_bits(&[&format!("Version {}", row.version_number), &row.agent_id]),
                tag: row.status.clone(),
            }),
        AgentKind::Pool => page.pools.iter().find(|row| row.id == id).map(|row| Row {
            id: row.id.clone(),
            title: row.name.clone(),
            sub: row.status.clone(),
            tag: format!("{} members", row.members.len()),
        }),
        AgentKind::Assignment => page
            .assignments
            .iter()
            .find(|row| row.id == id)
            .map(|row| Row {
                id: row.id.clone(),
                title: row.agent_name.clone(),
                sub: join_bits(&[&row.scope_path, &row.pool_id, &row.user_id]),
                tag: row.effective_status.clone(),
            }),
        AgentKind::Invocation => page
            .invocations
            .iter()
            .find(|row| row.id == id)
            .map(|row| Row {
                id: row.id.clone(),
                title: if row.turn_id.is_empty() {
                    row.id.clone()
                } else {
                    row.turn_id.clone()
                },
                sub: row.user_id.clone(),
                tag: row.outcome.clone(),
            }),
        AgentKind::Session => page
            .sessions
            .iter()
            .find(|row| row.id == id)
            .map(|row| Row {
                id: row.id.clone(),
                title: if row.conversation_key.is_empty() {
                    row.id.clone()
                } else {
                    row.conversation_key.clone()
                },
                sub: row.user_id.clone(),
                tag: row.effective_status.clone(),
            }),
    }
}

pub fn agent_rows(kind: AgentKind, page: &AgentPage) -> Vec<Row> {
    let ids: Vec<String> = match kind {
        AgentKind::Version => page.versions.iter().map(|row| row.id.clone()).collect(),
        AgentKind::Pool => page.pools.iter().map(|row| row.id.clone()).collect(),
        AgentKind::Assignment => page.assignments.iter().map(|row| row.id.clone()).collect(),
        AgentKind::Invocation => page.invocations.iter().map(|row| row.id.clone()).collect(),
        AgentKind::Session => page.sessions.iter().map(|row| row.id.clone()).collect(),
    };
    ids.iter()
        .filter_map(|id| agent_row(kind, page, id))
        .collect()
}

pub fn agent_row_matches(row: &Row, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    [&row.id, &row.title, &row.sub, &row.tag]
        .iter()
        .any(|field| field.to_lowercase().contains(&needle))
}

pub fn visible_agent_rows(kind: AgentKind, page: &AgentPage, query: &str) -> Vec<Row> {
    agent_rows(kind, page)
        .into_iter()
        .filter(|row| agent_row_matches(row, query))
        .collect()
}

pub fn pick_agent(page: &AgentPage, kind: AgentKind, id: &str) -> Pick {
    match agent_row(kind, page, id) {
        Some(row) => Pick::Show(row.id),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn picked_assignment<'a>(want: &str, got: Option<&'a Assignment>) -> Option<&'a Assignment> {
    got.filter(|assignment| assignment.id == want)
}

pub fn picked_agent<'a>(
    kind: AgentKind,
    want: &str,
    got: Option<&'a AgentDetail>,
) -> Option<&'a AgentDetail> {
    got.filter(|detail| match detail {
        AgentDetail::Version(row) => kind == AgentKind::Version && row.id == want,
        AgentDetail::Pool(row) => kind == AgentKind::Pool && row.id == want,
        AgentDetail::Assignment(row) => kind == AgentKind::Assignment && row.id == want,
        AgentDetail::Invocation(row) => kind == AgentKind::Invocation && row.id == want,
        AgentDetail::Session(row) => kind == AgentKind::Session && row.id == want,
    })
}

fn ts_text(value: i64) -> String {
    if value > 0 {
        format_millis(value)
    } else {
        "\u{2014}".to_owned()
    }
}

fn field_row(label: &str, value: &str) -> Element {
    rsx! {
        div { class: "it-field",
            dt { "{label}" }
            dd { "{value}" }
        }
    }
}

fn version_fields(row: &AgentVersion) -> Element {
    rsx! {
        dl { class: "it-fields",
            { field_row("Agent", &row.agent_name) }
            if !row.agent_id.is_empty() {
                { field_row("Agent ID", &row.agent_id) }
            }
            { field_row("Version", &row.version_number.to_string()) }
            { field_row("Status", &row.status) }
            { field_row("Revision", &row.version.to_string()) }
            { field_row("Created", &ts_text(row.created_at)) }
            { field_row("Updated", &ts_text(row.updated_at)) }
        }
        p { class: "it-muted", "Prompt content is not shown." }
    }
}

fn pool_fields(row: &AgentPool) -> Element {
    let members = if row.members.is_empty() {
        "No members".to_owned()
    } else {
        row.members.join(" \u{00b7} ")
    };
    rsx! {
        dl { class: "it-fields",
            { field_row("Pool", &row.name) }
            { field_row("Status", &row.status) }
            { field_row("Revision", &row.version.to_string()) }
            { field_row("Members", &members) }
            { field_row("Created", &ts_text(row.created_at)) }
            { field_row("Updated", &ts_text(row.updated_at)) }
        }
    }
}

fn agent_assign_fields(row: &AgentAssign) -> Element {
    rsx! {
        dl { class: "it-fields",
            { field_row("Agent", &row.agent_name) }
            { field_row("Version", &row.version_number.to_string()) }
            if !row.scope_path.is_empty() {
                { field_row("Scope", &row.scope_path) }
            }
            if !row.pool_id.is_empty() {
                { field_row("Pool", &row.pool_id) }
            }
            if !row.user_id.is_empty() {
                { field_row("User", &row.user_id) }
            }
            { field_row("Status", &row.effective_status) }
            { field_row("Revision", &row.version.to_string()) }
            { field_row("Created", &ts_text(row.created_at)) }
            { field_row("Updated", &ts_text(row.updated_at)) }
        }
    }
}

fn invocation_fields(row: &AgentInvocation) -> Element {
    rsx! {
        dl { class: "it-fields",
            { field_row("Outcome", &row.outcome) }
            if !row.turn_id.is_empty() {
                { field_row("Turn", &row.turn_id) }
            }
            if !row.user_id.is_empty() {
                { field_row("User", &row.user_id) }
            }
            if !row.agent_version_id.is_empty() {
                { field_row("Agent version", &row.agent_version_id) }
            }
            if !row.session_id.is_empty() {
                { field_row("Session", &row.session_id) }
            }
            if let Some(tokens) = row.input_tokens {
                { field_row("Input tokens", &tokens.to_string()) }
            }
            if let Some(tokens) = row.output_tokens {
                { field_row("Output tokens", &tokens.to_string()) }
            }
            { field_row("Created", &ts_text(row.created_at)) }
        }
    }
}

fn session_fields(row: &AgentSession) -> Element {
    rsx! {
        dl { class: "it-fields",
            { field_row("Status", &row.effective_status) }
            if !row.conversation_key.is_empty() {
                { field_row("Conversation", &row.conversation_key) }
            }
            if !row.user_id.is_empty() {
                { field_row("User", &row.user_id) }
            }
            if !row.assignment_id.is_empty() {
                { field_row("Assignment", &row.assignment_id) }
            }
            if !row.agent_assignment_id.is_empty() {
                { field_row("Agent assignment", &row.agent_assignment_id) }
            }
            { field_row("Generation", &row.generation.to_string()) }
            { field_row("Expires", &ts_text(row.expires_at)) }
            if row.last_used_at > 0 {
                { field_row("Last used", &ts_text(row.last_used_at)) }
            }
            { field_row("Created", &ts_text(row.created_at)) }
            { field_row("Updated", &ts_text(row.updated_at)) }
        }
    }
}

fn agent_detail_view(detail: &AgentDetail) -> Element {
    match detail {
        AgentDetail::Version(row) => version_fields(row),
        AgentDetail::Pool(row) => pool_fields(row),
        AgentDetail::Assignment(row) => agent_assign_fields(row),
        AgentDetail::Invocation(row) => invocation_fields(row),
        AgentDetail::Session(row) => session_fields(row),
    }
}

#[cfg(target_arch = "wasm32")]
fn focus_id(id: &str) {
    document::eval(&format!("document.getElementById({id:?})?.focus();"));
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_id(_id: &str) {}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more {
                "First page · more available"
            } else {
                "First page"
            };
            (count.to_string(), caption.to_owned())
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "it-head",
            p { class: "it-eyebrow", "Technology · {slug}" }
            h1 { class: "it-title", "{title}" }
        }
    }
}

fn fail_block(error: &ItError, retry: Callback<()>) -> Element {
    if *error == ItError::Unauthorized {
        rsx! {
            div { class: "it-signin", role: "alert",
                p { class: "it-signin-title", "Sign-in required" }
                p { class: "it-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "{error_line(error)}" }
                if retryable(error) || matches!(error, ItError::Conflict(_)) {
                    button {
                        class: "it-btn it-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn uncertain_copy(replay: bool) -> (&'static str, &'static str) {
    if replay {
        (
            "Result unknown. You can retry this change safely.",
            "The change may have been saved before the connection failed. Retry sends this same request again and will not apply it twice, or check the current state first.",
        )
    } else {
        (
            "Result unknown. Do not submit again yet.",
            "The change may have been saved before the connection failed. Reload and check the current state first. Submit again only if the change is still missing.",
        )
    }
}

fn uncertain_detail<'a>(message: &'a str, replay: bool) -> Option<&'a str> {
    if replay || message.is_empty() {
        None
    } else {
        Some(message)
    }
}

fn write_fail_block(error: &ItError, check: Callback<()>, replay: bool) -> Element {
    let (uncertain_title, uncertain_body) = uncertain_copy(replay);
    match error {
        ItError::Unauthorized => rsx! {
            div { class: "it-signin", role: "alert",
                p { class: "it-signin-title", "Sign-in required" }
                p { class: "it-muted", "{SIGN_IN_TEXT}" }
                p { class: "it-muted", "Nothing was submitted again. Reload to check the current state." }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Reload and check"
                }
            }
        },
        ItError::Denied(_) => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "{error_line(error)}" }
                p { class: "it-muted", "This attempt was rejected and not saved. Your access does not permit this change." }
            }
        },
        ItError::Conflict(message) => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "This changed since it was loaded. Reload the current state, then review again." }
                if !message.is_empty() {
                    p { class: "it-muted", "{message}" }
                }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Reload current state"
                }
            }
        },
        ItError::Uncertain(message) | ItError::Unavailable(message) => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "{uncertain_title}" }
                p { class: "it-muted", "{uncertain_body}" }
                if let Some(detail) = uncertain_detail(message, replay) {
                    p { class: "it-muted", "{detail}" }
                }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Check current state"
                }
            }
        },
        ItError::Invalid(message) => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "{message}" }
                p { class: "it-muted", "This attempt was rejected and not saved. Correct the details, then submit again." }
            }
        },
        ItError::NotFound => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "That record was not found. It may have changed or been removed." }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Reload current state"
                }
            }
        },
    }
}

fn preview_fail_block(error: &ItError, retry: Callback<()>, check: Callback<()>) -> Element {
    if matches!(error, ItError::Conflict(_)) {
        write_fail_block(error, check, false)
    } else {
        fail_block(error, retry)
    }
}

#[derive(Clone)]
pub struct PortHandle(pub Arc<dyn ItPort>);

impl PartialEq for PortHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn entry_fields(entry: &Entry, assignments: usize, linked: usize) -> Element {
    rsx! {
        dl { class: "it-fields",
            div { class: "it-field", dt { "Kind" } dd { "{entry.kind}" } }
            div { class: "it-field", dt { "Status" } dd { "{entry.status}" } }
            if !entry.access_status.is_empty() {
                div { class: "it-field", dt { "Access status" } dd { "{entry.access_status}" } }
            }
            if !entry.email.is_empty() {
                div { class: "it-field", dt { "Email" } dd { "{entry.email}" } }
            }
            if !entry.user_id.is_empty() {
                div { class: "it-field", dt { "User" } dd { "{entry.user_id}" } }
            }
            if !entry.person_id.is_empty() {
                div { class: "it-field", dt { "Person" } dd { "{entry.person_id}" } }
            }
            if !entry.connection_id.is_empty() {
                div { class: "it-field", dt { "Connection" } dd { "{entry.connection_id}" } }
            }
            if !entry.external_id.is_empty() {
                div { class: "it-field", dt { "External ID" } dd { "{entry.external_id}" } }
            }
            if !entry.source.is_empty() {
                div { class: "it-field", dt { "Source" } dd { "{entry.source}" } }
            }
            if !entry.sync.is_empty() {
                div { class: "it-field", dt { "Sync" } dd { "{entry.sync}" } }
            }
            if !entry.account.is_empty() {
                div { class: "it-field", dt { "Account" } dd { "{entry.account}" } }
            }
            div { class: "it-field", dt { "Assignments" } dd { "{assignments}" } }
            div { class: "it-field", dt { "Linked" } dd { "{linked}" } }
        }
    }
}

#[component]
fn EntryDetailView(port: PortHandle, detail: EntryDetail) -> Element {
    let mut open_assignment = use_signal(|| None::<(String, String)>);
    let mut open_linked = use_signal(|| None::<(String, String)>);
    let linked_port = port.0.clone();
    let linked = use_resource(move || {
        let p = linked_port.clone();
        async move {
            match open_linked.read().clone() {
                Some(scope) => Some((scope.clone(), p.get_entry(&scope.1).await)),
                None => None,
            }
        }
    });
    let owner = detail.entry.id.clone();
    let open_asg = open_assignment
        .read()
        .clone()
        .filter(|(who, _)| *who == owner)
        .and_then(|(_, id)| {
            detail
                .assignments
                .iter()
                .find(|item| item.id == id)
                .cloned()
        });
    let open_link = open_linked
        .read()
        .clone()
        .filter(|(who, _)| *who == owner);
    let open_link_id = open_link.as_ref().map(|(_, id)| id.clone());
    let got_linked = linked.read();
    let linked_now = scoped_record(&*got_linked, &open_link);
    let retry_linked = Callback::new(move |_: ()| {
        let mut r = linked;
        r.restart();
    });
    let assignment_items: Vec<(String, Assignment)> = detail
        .assignments
        .iter()
        .map(|item| (owner.clone(), item.clone()))
        .collect();
    let linked_items: Vec<(String, Entry)> = detail
        .linked
        .iter()
        .map(|item| (owner.clone(), item.clone()))
        .collect();
    let assignment_count = detail.assignments.len();
    let linked_count = detail.linked.len();
    let entry = detail.entry.clone();
    rsx! {
        div {
            { entry_fields(&entry, assignment_count, linked_count) }
            div { class: "it-related",
                h3 { class: "it-related-title", "Assignments" }
                if assignment_count == 0 {
                    p { class: "it-muted", "No assignments on this record." }
                }
                div { class: "it-rows",
                    for pair in assignment_items {
                        button {
                            key: "{pair.1.id}",
                            class: if open_asg.as_ref().map(|open| open.id == pair.1.id).unwrap_or(false) { "it-row it-row-active" } else { "it-row" },
                            aria_pressed: if open_asg.as_ref().map(|open| open.id == pair.1.id).unwrap_or(false) { "true" } else { "false" },
                            onclick: move |_| {
                                let next = (pair.0.clone(), pair.1.id.clone());
                                if open_assignment.read().clone() == Some(next.clone()) {
                                    open_assignment.set(None);
                                } else {
                                    open_assignment.set(Some(next));
                                }
                            },
                            span {
                                span { class: "it-row-title", "{pair.1.role}" }
                                span { class: "it-row-sub", "{join_bits(&[&pair.1.user_id, &pair.1.scope_kind])}" }
                            }
                            span { class: "it-row-amount", "{state_line(pair.1.active)}" }
                        }
                    }
                }
                if let Some(assignment) = &open_asg {
                    { assignment_detail(assignment) }
                }
            }
            div { class: "it-related",
                h3 { class: "it-related-title", "Linked records" }
                if linked_count == 0 {
                    p { class: "it-muted", "No linked records." }
                }
                div { class: "it-rows",
                    for pair in linked_items {
                        button {
                            key: "{pair.1.id}",
                            class: if open_link_id.as_ref() == Some(&pair.1.id) { "it-row it-row-active" } else { "it-row" },
                            aria_pressed: if open_link_id.as_ref() == Some(&pair.1.id) { "true" } else { "false" },
                            onclick: move |_| {
                                let next = (pair.0.clone(), pair.1.id.clone());
                                if open_linked.read().clone() == Some(next.clone()) {
                                    open_linked.set(None);
                                } else {
                                    open_linked.set(Some(next));
                                }
                            },
                            span {
                                span { class: "it-row-title", "{pair.1.label}" }
                                span { class: "it-row-sub", "{join_bits(&[&pair.1.kind, &pair.1.status])}" }
                            }
                            span { class: "it-row-amount", "{pair.1.sync}" }
                        }
                    }
                }
                if open_link_id.is_some() {
                    match view(linked_now.as_ref()) {
                        View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_linked),
                        View::Ready(Some(linked_detail)) if Some(&linked_detail.entry.id) == open_link_id.as_ref() => {
                            let linked_entry = linked_detail.entry.clone();
                            let linked_assignments = linked_detail.assignments.len();
                            let linked_linked = linked_detail.linked.len();
                            rsx! {
                                div {
                                    { entry_fields(&linked_entry, linked_assignments, linked_linked) }
                                    for item in linked_detail.assignments.clone() {
                                        p { class: "it-muted", "{join_bits(&[&item.role, &item.user_id, &item.scope_kind])} ({state_line(item.active)})" }
                                    }
                                }
                            }
                        }
                        View::Ready(Some(_)) => fail_block(&ItError::Unavailable("malformed entry record".to_owned()), retry_linked),
                        View::Ready(None) => not_found("Linked record not found"),
                    }
                }
            }
        }
    }
}

fn assignment_detail(assignment: &Assignment) -> Element {
    rsx! {
        dl { class: "it-fields",
            div { class: "it-field", dt { "Role" } dd { "{assignment.role}" } }
            div { class: "it-field", dt { "User" } dd { "{assignment.user_id}" } }
            div { class: "it-field", dt { "Scope" } dd { "{assignment.scope_kind}" } }
            div { class: "it-field", dt { "Source" } dd { "{assignment.source}" } }
            div { class: "it-field", dt { "Version" } dd { "{assignment.version}" } }
            div { class: "it-field", dt { "State" } dd { "{state_line(assignment.active)}" } }
            if !assignment.company_id.is_empty() {
                div { class: "it-field", dt { "Company" } dd { "{assignment.company_id}" } }
            }
            if let Some(branch_id) = &assignment.branch_id {
                div { class: "it-field", dt { "Branch" } dd { "{branch_id}" } }
            }
            if let Some(scope_node_id) = &assignment.scope_node_id {
                div { class: "it-field", dt { "Scope node" } dd { "{scope_node_id}" } }
            }
            if let Some(person_id) = &assignment.person_id {
                div { class: "it-field", dt { "Person" } dd { "{person_id}" } }
            }
            if let Some(connection_id) = &assignment.connection_id {
                div { class: "it-field", dt { "Connection" } dd { "{connection_id}" } }
            }
            if let Some(group_name) = &assignment.group_name {
                div { class: "it-field", dt { "Directory group" } dd { "{group_name}" } }
            }
            if let Some(identity_status) = &assignment.identity_status {
                div { class: "it-field", dt { "Identity status" } dd { "{identity_status}" } }
            }
            if let Some(login_policy) = &assignment.login_policy {
                div { class: "it-field", dt { "Login policy" } dd { "{login_policy}" } }
            }
            if let Some(connection_status) = &assignment.connection_status {
                div { class: "it-field", dt { "Connection status" } dd { "{connection_status}" } }
            }
            if let Some(enabled) = assignment.directory_enabled {
                div { class: "it-field", dt { "Directory enabled" } dd { if enabled { "Yes" } else { "No" } } }
            }
            if assignment.valid_from > 0 {
                div { class: "it-field", dt { "Valid from" } dd { "{ts_text(assignment.valid_from)}" } }
            }
            if assignment.valid_until > 0 {
                div { class: "it-field", dt { "Valid until" } dd { "{ts_text(assignment.valid_until)}" } }
            }
            if let Some(revoked_at) = assignment.revoked_at {
                div { class: "it-field", dt { "Revoked" } dd { "{ts_text(revoked_at)}" } }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevokeAttempt {
    pub assignment: Assignment,
    pub reason: String,
    pub key: String,
}

pub fn can_revoke(assignment: &Assignment) -> bool {
    assignment.active
        && assignment.revoked_at.is_none()
        && (1..=1_000_000_000).contains(&assignment.version)
}

pub fn can_revoke_agent(assign: &AgentAssign) -> bool {
    assign.status == "active"
        && (1..=1_000_000_000).contains(&assign.version)
        && agent_id_ok(&assign.id)
}

fn assignment_panel(
    assignment: &Assignment,
    reason: Signal<String>,
    attempt: Signal<Option<RevokeAttempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<ItError>>,
    busy: bool,
    check: Callback<()>,
) -> Element {
    let target = assignment.clone();
    let reason_text = reason.read().clone();
    let reason_ok = revoke_reason_ok(&reason_text);
    let show_reason_error = !reason_text.trim().is_empty() && !reason_ok;
    let got_notice = notice.read().clone();
    let got_failed = failed.read().clone();
    let locked = got_failed.as_ref().is_some_and(write_locked);
    let reason_hint_id = "it-revoke-reason-hint";
    let reason_error_id = "it-revoke-reason-error";
    let reason_describedby = if show_reason_error {
        format!("{reason_hint_id} {reason_error_id}")
    } else {
        reason_hint_id.to_owned()
    };
    rsx! {
        { assignment_detail(assignment) }
        div { class: "it-revoke",
            if can_revoke(assignment) {
                label { class: "it-revoke-label", for: "it-revoke-reason",
                    "Revoke reason"
                    textarea {
                        id: "it-revoke-reason",
                        class: "it-search-input",
                        rows: "3",
                        value: "{reason_text}",
                        placeholder: "Why is this access being removed?",
                        aria_label: "Revoke reason",
                        aria_describedby: "{reason_describedby}",
                        aria_invalid: if show_reason_error { "true" } else { "false" },
                        disabled: busy || locked,
                        oninput: move |evt| {
                            let mut r = reason;
                            r.set(evt.value());
                            if matches!(failed.read().clone(), Some(ItError::Invalid(_))) {
                                let mut f = failed;
                                f.set(None);
                            }
                        },
                    }
                }
                p { id: "{reason_hint_id}", class: "it-muted", "A reason of 3 to 1,000 characters is required. Revoking needs iam.manage access." }
                if show_reason_error {
                    p { id: "{reason_error_id}", class: "it-error", role: "alert", "Use 3 to 1,000 characters, without control characters." }
                }
                div { class: "it-action-row",
                    button {
                        class: "it-btn",
                        disabled: busy || locked || !reason_ok,
                        onclick: move |_| {
                            let attempt_now = attempt.read().clone();
                            let failed_now = failed.read().clone();
                            if revoke_blocked(&attempt_now, &failed_now) {
                                return;
                            }
                            let text = reason.read().trim().to_owned();
                            let key = revoke_key(&target, &text);
                            let mut a = attempt;
                            a.set(Some(RevokeAttempt {
                                assignment: target.clone(),
                                reason: text,
                                key,
                            }));
                            let mut m = notice;
                            m.set(None);
                            let mut f = failed;
                            f.set(None);
                        },
                        "Revoke assignment"
                    }
                    button {
                        class: "it-btn it-btn-ghost",
                        disabled: busy || locked,
                        onclick: move |_| {
                            let mut r = reason;
                            r.set(String::new());
                            let mut f = failed;
                            f.set(None);
                        },
                        "Clear reason"
                    }
                }
                if busy {
                    p { class: "it-muted", role: "status", "Revoking…" }
                }
            }
            if !can_revoke(assignment) {
                p { class: "it-muted", "This assignment is already inactive. No action is available." }
            }
            if let Some(text) = &got_notice {
                p { class: "it-done", role: "status", "{text}" }
            }
            if let Some(error) = &got_failed {
                { write_fail_block(error, check, false) }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRevokeAttempt {
    pub assign: AgentAssign,
    pub reason: String,
    pub key: String,
}

fn agent_revoke_panel(
    assign: &AgentAssign,
    reason: Signal<String>,
    attempt: Signal<Option<AgentRevokeAttempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<ItError>>,
    busy: bool,
    check: Callback<()>,
) -> Element {
    let target = assign.clone();
    let reason_text = reason.read().clone();
    let reason_ok = revoke_reason_ok(&reason_text);
    let show_reason_error = !reason_text.trim().is_empty() && !reason_ok;
    let got_notice = notice.read().clone();
    let got_failed = failed.read().clone();
    let locked = got_failed.as_ref().is_some_and(write_locked);
    let reason_hint_id = "it-agent-revoke-reason-hint";
    let reason_error_id = "it-agent-revoke-reason-error";
    let reason_describedby = if show_reason_error {
        format!("{reason_hint_id} {reason_error_id}")
    } else {
        reason_hint_id.to_owned()
    };
    rsx! {
        div { class: "it-revoke",
            if can_revoke_agent(assign) {
                label { class: "it-revoke-label", for: "it-agent-revoke-reason",
                    "Revoke reason"
                    textarea {
                        id: "it-agent-revoke-reason",
                        class: "it-search-input",
                        rows: "3",
                        value: "{reason_text}",
                        placeholder: "Why is this agent assignment being revoked?",
                        aria_label: "Agent assignment revoke reason",
                        aria_describedby: "{reason_describedby}",
                        aria_invalid: if show_reason_error { "true" } else { "false" },
                        disabled: busy || locked,
                        oninput: move |evt| {
                            let mut r = reason;
                            r.set(evt.value());
                            if matches!(failed.read().clone(), Some(ItError::Invalid(_))) {
                                let mut f = failed;
                                f.set(None);
                            }
                        },
                    }
                }
                p { id: "{reason_hint_id}", class: "it-muted", "A reason of 3 to 1,000 characters is required. Revoking needs ai.manage access." }
                if show_reason_error {
                    p { id: "{reason_error_id}", class: "it-error", role: "alert", "Use 3 to 1,000 characters, without control characters." }
                }
                div { class: "it-action-row",
                    button {
                        class: "it-btn",
                        disabled: busy || locked || !reason_ok,
                        onclick: move |_| {
                            let attempt_now = attempt.read().clone();
                            let failed_now = failed.read().clone();
                            if revoke_blocked(&attempt_now, &failed_now) {
                                return;
                            }
                            let text = reason.read().trim().to_owned();
                            let key = agent_revoke_key(&target, &text);
                            let mut a = attempt;
                            a.set(Some(AgentRevokeAttempt {
                                assign: target.clone(),
                                reason: text,
                                key,
                            }));
                            let mut m = notice;
                            m.set(None);
                            let mut f = failed;
                            f.set(None);
                        },
                        "Revoke agent assignment"
                    }
                    button {
                        class: "it-btn it-btn-ghost",
                        disabled: busy || locked,
                        onclick: move |_| {
                            let mut r = reason;
                            r.set(String::new());
                            let mut f = failed;
                            f.set(None);
                        },
                        "Clear reason"
                    }
                }
                if busy {
                    p { class: "it-muted", role: "status", "Revoking…" }
                }
            }
            if !can_revoke_agent(assign) {
                p { class: "it-muted", "This agent assignment is not active. No action is available." }
            }
            if let Some(text) = &got_notice {
                p { class: "it-done", role: "status", "{text}" }
            }
            if let Some(error) = &got_failed {
                { write_fail_block(error, check, false) }
            }
        }
    }
}

#[allow(non_snake_case)]
struct ApprovalBridge(Arc<dyn ItPort>);

impl ApprovalPort for ApprovalBridge {
    fn list_queue<'a>(&'a self) -> ApprovalFut<'a, ApprovalQueue> {
        self.0.list_approvals()
    }

    fn get_evidence<'a>(
        &'a self,
        kind: &'a str,
        record_id: &'a str,
    ) -> ApprovalFut<'a, ApprovalEvidence> {
        self.0.get_approval_evidence(kind, record_id)
    }

    fn reroute_approval<'a>(
        &'a self,
        input: &'a RerouteInput,
        key: &'a str,
    ) -> ApprovalFut<'a, RerouteReceipt> {
        self.0.reroute_approval(input, key)
    }

    fn scope_stamp(&self) -> String {
        self.0.approval_scope_stamp()
    }
}

#[allow(non_snake_case)]
pub fn ApprovalSection(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    let bridge: Arc<dyn ApprovalPort> = Arc::new(ApprovalBridge(port));
    rsx! {
        div { key: "{key}",
            section { class: "it-admin-section", aria_label: "Approval administration",
                { ApprovalList(bridge, holding_slug) }
            }
        }
    }
}

#[allow(non_snake_case)]
struct AiBridge(Arc<dyn ItPort>);

impl AiAdminPort for AiBridge {
    fn load<'a>(&'a self) -> AiFut<'a, AiOverview> {
        self.0.ai_overview()
    }

    fn discover<'a>(&'a self, input: &'a AiDiscoveryInput) -> AiFut<'a, AiDiscovery> {
        self.0.ai_discover(input)
    }

    fn save<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a AiConnectionInput,
        key: &'a str,
    ) -> AiFut<'a, AiSaveReceipt> {
        self.0.ai_save(id, input, key)
    }

    fn test<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> AiFut<'a, AiTestReceipt> {
        self.0.ai_test(id, expected_version, key)
    }

    fn activate<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> AiFut<'a, AiVersionReceipt> {
        self.0.ai_activate(id, expected_version, key)
    }

    fn set_disabled<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        disable_uses: bool,
        remove: bool,
        key: &'a str,
    ) -> AiFut<'a, AiVersionReceipt> {
        self.0
            .ai_set_disabled(id, expected_version, disable_uses, remove, key)
    }

    fn select<'a>(&'a self, input: &'a AiSelectionInput, key: &'a str) -> AiFut<'a, i64> {
        self.0.ai_select(input, key)
    }
}

#[allow(non_snake_case)]
pub fn AiAdminSection(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    let bridge: Arc<dyn AiAdminPort> = Arc::new(AiBridge(port));
    rsx! {
        div { key: "{key}",
            section { class: "it-admin-section", aria_label: "AI providers",
                { ai_admin(bridge, holding_slug) }
            }
        }
    }
}

#[allow(non_snake_case)]
struct NotificationBridge(Arc<dyn ItPort>);

impl NotificationPort for NotificationBridge {
    fn get_settings<'a>(&'a self) -> PushFut<'a, PushSettings> {
        self.0.get_notification_settings()
    }

    fn save_preferences<'a>(
        &'a self,
        input: &'a PushPreferenceInput,
        key: &'a str,
    ) -> PushFut<'a, ()> {
        self.0.save_notification_preferences(input, key)
    }

    fn scope_stamp(&self) -> String {
        self.0.notification_scope_stamp()
    }
}

#[allow(non_snake_case)]
pub fn NotificationsSection(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    let bridge: Arc<dyn NotificationPort> = Arc::new(NotificationBridge(port));
    rsx! {
        div { key: "{key}",
            section { class: "it-admin-section", aria_label: "Notification settings",
                { Notifications(bridge, holding_slug) }
            }
        }
    }
}

#[allow(non_snake_case)]
struct ExecutiveBridge(Arc<dyn ItPort>);

impl ExecutivePort for ExecutiveBridge {
    fn library<'a>(&'a self) -> ExecutiveFut<'a, ExecutiveLibrary> {
        self.0.list_executive_reports()
    }

    fn view<'a>(&'a self, report_id: &'a str) -> ExecutiveFut<'a, ReportView> {
        self.0.get_executive_report(report_id)
    }

    fn data<'a>(&'a self, report_id: &'a str) -> ExecutiveFut<'a, ReportData> {
        self.0.get_executive_data(report_id)
    }

    fn recipients<'a>(
        &'a self,
        report_id: &'a str,
        query: &'a str,
    ) -> ExecutiveFut<'a, Vec<Recipient>> {
        self.0.search_executive_recipients(report_id, query)
    }

    fn preview_contexts<'a>(
        &'a self,
        report_id: &'a str,
        recipient_id: &'a str,
    ) -> ExecutiveFut<'a, Vec<PreviewContextChoice>> {
        self.0
            .get_executive_preview_contexts(report_id, recipient_id)
    }

    fn create<'a>(&'a self, title: &'a str, key: &'a str) -> ExecutiveFut<'a, String> {
        self.0.create_executive_report(title, key)
    }

    fn preview<'a>(&'a self, request: &'a ShareRequest) -> ExecutiveFut<'a, SharePreview> {
        self.0.preview_executive_share(request)
    }

    fn share<'a>(&'a self, request: &'a ShareRequest, key: &'a str) -> ExecutiveFut<'a, String> {
        self.0.share_executive_report(request, key)
    }

    fn revoke_share<'a>(
        &'a self,
        report_id: &'a str,
        share_id: &'a str,
        key: &'a str,
    ) -> ExecutiveFut<'a, String> {
        self.0.revoke_executive_share(report_id, share_id, key)
    }

    fn save<'a>(
        &'a self,
        request: &'a crate::executive::SaveRequest,
        key: &'a str,
    ) -> ExecutiveFut<'a, i64> {
        self.0.save_executive_report(request, key)
    }

    fn restore<'a>(
        &'a self,
        report_id: &'a str,
        version: i64,
        expected_version: i64,
        key: &'a str,
    ) -> ExecutiveFut<'a, i64> {
        self.0
            .restore_executive_report(report_id, version, expected_version, key)
    }

    fn scope_stamp(&self) -> String {
        self.0.executive_scope_stamp()
    }
}

#[allow(non_snake_case)]
pub fn ExecutiveSection(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    let bridge: Arc<dyn ExecutivePort> = Arc::new(ExecutiveBridge(port));
    rsx! {
        div { key: "{key}",
            section { class: "it-admin-section", aria_label: "Executive reports",
                { ExecutiveList(bridge, holding_slug) }
            }
        }
    }
}

#[allow(non_snake_case)]
struct ReadinessBridge(Arc<dyn ItPort>);

impl ReadinessPort for ReadinessBridge {
    fn readiness<'a>(&'a self) -> Fut<'a, Readiness> {
        self.0.get_readiness()
    }

    fn features<'a>(&'a self) -> Fut<'a, Vec<Feature>> {
        self.0.list_pilot_features()
    }

    fn set_rollout<'a>(
        &'a self,
        feature: &'a Feature,
        state: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RolloutReceipt> {
        self.0.set_pilot_rollout(feature, state, reason, key)
    }

    fn platform_health<'a>(&'a self) -> Fut<'a, PlatformHealth> {
        self.0.get_platform_health()
    }

    fn scope_stamp(&self) -> String {
        self.0.readiness_scope_stamp()
    }
}

#[allow(non_snake_case)]
pub fn ReadinessSection(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    let bridge: Arc<dyn ReadinessPort> = Arc::new(ReadinessBridge(port));
    rsx! {
        div { key: "{key}",
            section { class: "it-admin-section", aria_label: "Business readiness",
                { ReadinessSuite(bridge, holding_slug) }
            }
        }
    }
}

#[allow(non_snake_case)]
struct UsageBridge(Arc<dyn ItPort>);

impl UsagePort for UsageBridge {
    fn usage<'a>(&'a self, month: &'a str) -> UsageFut<'a, UsageReport> {
        self.0.get_usage(month)
    }

    fn platform_usage<'a>(
        &'a self,
        month: &'a str,
        holding_id: Option<&'a str>,
    ) -> UsageFut<'a, UsageReport> {
        self.0.get_platform_usage(month, holding_id)
    }

    fn scope_stamp(&self) -> String {
        self.0.usage_scope_stamp()
    }
}

#[allow(non_snake_case)]
struct DirectoryBridge(Arc<dyn ItPort>);

impl DirectoryPort for DirectoryBridge {
    fn list_directory<'a>(&'a self) -> DirFut<'a, DirectoryData> {
        self.0.list_directory()
    }

    fn retry_job<'a>(&'a self, job: &'a DirJob, key: &'a str) -> DirFut<'a, DirReceipt> {
        self.0.retry_job(job, key)
    }

    fn cancel_job<'a>(&'a self, job: &'a DirJob, key: &'a str) -> DirFut<'a, DirReceipt> {
        self.0.cancel_job(job, key)
    }

    fn refresh_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirRefresh> {
        self.0.refresh_connection(connection, key)
    }

    fn configure_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        write_enabled: bool,
        key: &'a str,
    ) -> DirFut<'a, bool> {
        self.0.configure_connection(connection, write_enabled, key)
    }

    fn preview_change<'a>(&'a self, change: &'a DirChange) -> DirFut<'a, DirPreview> {
        self.0.preview_directory_change(change)
    }

    fn submit_change<'a>(
        &'a self,
        change: &'a DirChange,
        token: &'a str,
        direct: bool,
        key: &'a str,
    ) -> DirFut<'a, DirSubmit> {
        self.0.submit_directory_change(change, token, direct, key)
    }

    fn apply_review<'a>(
        &'a self,
        job: &'a DirJob,
        decision: &'a str,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        self.0.apply_directory_review(job, decision, key)
    }

    fn save_connection<'a>(
        &'a self,
        input: &'a DirConnectionInput,
        key: &'a str,
    ) -> DirFut<'a, DirSaveReceipt> {
        self.0.save_directory_connection(input, key)
    }

    fn test_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirTestReceipt> {
        self.0.test_directory_connection(connection, key)
    }

    fn activate_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        self.0.activate_directory_connection(connection, key)
    }

    fn disable_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        self.0.disable_directory_connection(connection, key)
    }

    fn scope_stamp(&self) -> String {
        self.0.directory_scope_stamp()
    }
}

#[allow(non_snake_case)]
pub fn DirectorySection(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    let bridge: Arc<dyn DirectoryPort> = Arc::new(DirectoryBridge(port));
    rsx! {
        div { key: "{key}",
            section { class: "it-admin-section", aria_label: "Directory",
                { DirectoryList(bridge, holding_slug) }
            }
        }
    }
}

#[allow(non_snake_case)]
struct GpoBridge(Arc<dyn ItPort>);

impl GpoPort for GpoBridge {
    fn list_gpo<'a>(&'a self) -> GpoFut<'a, GpoOverview> {
        self.0.list_gpo_overview()
    }

    fn preview_policy<'a>(&'a self, input: &'a GpoPolicyInput) -> GpoFut<'a, GpoPreview> {
        self.0.preview_gpo_policy(input)
    }

    fn publish_policy<'a>(
        &'a self,
        input: &'a GpoPolicyInput,
        token: &'a str,
        key: &'a str,
    ) -> GpoFut<'a, GpoReceipt> {
        self.0.publish_gpo_policy(input, token, key)
    }

    fn scope_stamp(&self) -> String {
        self.0.gpo_scope_stamp()
    }
}

#[allow(non_snake_case)]
pub fn PoliciesSection(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    let bridge: Arc<dyn GpoPort> = Arc::new(GpoBridge(port));
    rsx! {
        div { key: "{key}",
            section { class: "it-admin-section", aria_label: "Policies",
                { PoliciesList(bridge, holding_slug) }
            }
        }
    }
}

#[allow(non_snake_case)]
struct ResourcesBridge(Arc<dyn ItPort>);

impl ResourcesPort for ResourcesBridge {
    fn list_resources<'a>(&'a self) -> ResFut<'a, ResourcesData> {
        self.0.list_resources()
    }

    fn retry_operation<'a>(&'a self, operation: &'a ResOperation, key: &'a str) -> ResFut<'a, ResReceipt> {
        self.0.retry_operation(operation, key)
    }

    fn preview_provisioning<'a>(&'a self, input: &'a ResProvisioning) -> ResFut<'a, ResPreview> {
        self.0.preview_provisioning(input)
    }

    fn apply_provisioning<'a>(
        &'a self,
        input: &'a ResProvisioning,
        token: &'a str,
        key: &'a str,
    ) -> ResFut<'a, ResApply> {
        self.0.apply_provisioning(input, token, key)
    }

    fn scope_stamp(&self) -> String {
        self.0.resources_scope_stamp()
    }
}

#[allow(non_snake_case)]
pub fn ResourcesSection(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    let bridge: Arc<dyn ResourcesPort> = Arc::new(ResourcesBridge(port));
    rsx! {
        div { key: "{key}",
            section { class: "it-admin-section", aria_label: "Resources",
                { ResourcesList(bridge, holding_slug) }
            }
        }
    }
}

#[allow(non_snake_case)]
struct SettingsBridge(Arc<dyn ItPort>);

impl SettingsPort for SettingsBridge {
    fn list_settings<'a>(&'a self) -> SetFut<'a, SettingsData> {
        self.0.list_settings()
    }

    fn propose_mapping<'a>(
        &'a self,
        proposal: &'a MappingProposal,
        key: &'a str,
    ) -> SetFut<'a, SetReceipt> {
        self.0.propose_mapping(proposal, key)
    }

    fn scope_stamp(&self) -> String {
        self.0.settings_scope_stamp()
    }
}

#[allow(non_snake_case)]
pub fn SettingsSection(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    let bridge: Arc<dyn SettingsPort> = Arc::new(SettingsBridge(port));
    rsx! {
        div { key: "{key}",
            section { class: "it-admin-section", aria_label: "Access settings",
                { SettingsList(bridge, holding_slug) }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn UsageSection(port: Arc<dyn ItPort>, holding_slug: String, month: String) -> Element {
    let key = format!("{}\u{1f}{}", scope_key(&port, &holding_slug), month);
    let bridge: Arc<dyn UsagePort> = Arc::new(UsageBridge(port));
    rsx! {
        div { key: "{key}",
            section { class: "it-admin-section", aria_label: "Usage and cost details",
                { UsageList(bridge, holding_slug, month) }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PlatformUsageSection(port: Arc<dyn ItPort>, month: String) -> Element {
    let key = format!("{}\u{1f}{}", scope_key(&port, ""), month);
    let bridge: Arc<dyn UsagePort> = Arc::new(UsageBridge(port));
    rsx! {
        div { key: "{key}",
            section { class: "it-admin-section", aria_label: "Customer usage",
                { PlatformUsageList(bridge, month) }
            }
        }
    }
}

pub fn it_home(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    rsx! {
        div { key: "{key}",
            HomeBody { port: PortHandle(port), holding_slug: holding_slug }
        }
    }
}

#[allow(non_snake_case)]
#[component]
fn HomeBody(port: PortHandle, holding_slug: String) -> Element {
    let port = port.0;
    let first = port.clone();
    let entries = use_resource(move || {
        let p = first.clone();
        async move { p.list_entries(None).await }
    });
    let second = port.clone();
    let assignments = use_resource(move || {
        let p = second.clone();
        async move { p.list_assignments().await }
    });
    let third = port.clone();
    let agents = use_resource(move || {
        let p = third.clone();
        async move { p.list_agents().await }
    });
    let fourth = port.clone();
    let approvals = use_resource(move || {
        let p = fourth.clone();
        async move { p.list_approvals().await }
    });
    let fifth = port.clone();
    let ai_overview_r = use_resource(move || {
        let p = fifth.clone();
        async move { p.ai_overview().await }
    });
    let sixth = port.clone();
    let notifications = use_resource(move || {
        let p = sixth.clone();
        async move { p.get_notification_settings().await }
    });
    let seventh = port.clone();
    let executive = use_resource(move || {
        let p = seventh.clone();
        async move { p.list_executive_reports().await }
    });
    let eighth = port.clone();
    let readiness = use_resource(move || {
        let p = eighth.clone();
        async move { p.get_readiness().await }
    });
    let tenth = port.clone();
    let snapshot_r = use_resource(move || {
        let p = tenth.clone();
        async move { p.get_access_snapshot().await }
    });
    let ninth = port.clone();
    let usage = use_resource(move || {
        let p = ninth.clone();
        async move {
            let m = bangkok_month().await;
            if m.is_empty() {
                (m, Err(ItError::Invalid("month is required".to_owned())))
            } else {
                let outcome = p.get_usage(&m).await;
                (m, outcome)
            }
        }
    });
    let eleventh = port.clone();
    let directory_r = use_resource(move || {
        let p = eleventh.clone();
        async move { p.list_directory().await }
    });
    let twelfth = port.clone();
    let resources_r = use_resource(move || {
        let p = twelfth.clone();
        async move { p.list_resources().await }
    });
    let thirteenth = port.clone();
    let settings_r = use_resource(move || {
        let p = thirteenth.clone();
        async move { p.list_settings().await }
    });
    let got_entries = entries.read();
    let (ent_value, ent_caption) = tile(view((*got_entries).as_ref()), |page: &EntryPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_assignments = assignments.read();
    let (asg_value, asg_caption) = tile(
        view((*got_assignments).as_ref()),
        |page: &AssignmentPage| (page.items.len(), false),
    );
    let got_agents = agents.read();
    let (agt_value, agt_caption) = tile(view((*got_agents).as_ref()), |page: &AgentPage| {
        (
            page.versions.len() + page.pools.len() + page.assignments.len(),
            false,
        )
    });
    let got_approvals = approvals.read();
    let approval_queue: Option<ApprovalQueue> = (*got_approvals)
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .cloned();
    let appr_grant = approval_grant((*got_approvals).as_ref());
    let (apv_value, apv_caption) = tile(view((*got_approvals).as_ref()), |page: &ApprovalQueue| {
        (page.approvals.len(), false)
    });
    let blocked = approval_queue.as_ref().map(blocked_count).unwrap_or(0);
    let blocked_caption = match &*got_approvals {
        Some(Ok(_)) if blocked == 0 => "No blocked routes".to_owned(),
        Some(Ok(_)) => format!("{blocked} blocked route(s)"),
        _ => apv_caption.clone(),
    };
    let got_ai = ai_overview_r.read();
    let ai_g = ai_grant((*got_ai).as_ref());
    let (ai_value, ai_caption) = tile(view((*got_ai).as_ref()), |page: &AiOverview| {
        (page.connections.len(), false)
    });
    let ai_caption = match &*got_ai {
        Some(Ok(page)) if page.key_storage_ready => "Key storage ready".to_owned(),
        Some(Ok(_)) => "Key storage unavailable".to_owned(),
        _ => ai_caption,
    };
    let got_notif = notifications.read();
    let notif_g = notification_grant((*got_notif).as_ref());
    let (notif_value, notif_caption) = tile(view((*got_notif).as_ref()), |page: &PushSettings| {
        (page.device_count.max(0) as usize, false)
    });
    let notif_caption = match &*got_notif {
        Some(Ok(page)) if !page.available => "Push unavailable".to_owned(),
        Some(Ok(page)) => match page.preferences.as_ref().map(|prefs| prefs.enabled) {
            Some(true) => "Push on".to_owned(),
            _ => "Push off".to_owned(),
        },
        _ => notif_caption,
    };
    let got_exec = executive.read();
    let exec_g = executive_grant((*got_exec).as_ref());
    let (exec_value, exec_caption) = tile(view((*got_exec).as_ref()), |page: &ExecutiveLibrary| {
        (page.reports.len(), false)
    });
    let exec_caption = match &*got_exec {
        Some(Ok(page)) if page.can_create => "Can create reports".to_owned(),
        Some(Ok(_)) => "View only".to_owned(),
        _ => exec_caption,
    };
    let got_ready = readiness.read();
    let ready_g = readiness_grant((*got_ready).as_ref());
    let (ready_value, ready_caption) = tile(view((*got_ready).as_ref()), |page: &Readiness| {
        (pending_gate_count(&page.capabilities), false)
    });
    let ready_caption = match &*got_ready {
        Some(Ok(page)) if !page.release_acceptance.state.is_empty() => {
            page.release_acceptance.state.clone()
        }
        _ => ready_caption,
    };
    let got_usage = usage.read();
    let (usage_month, usage_outcome): (String, Option<Result<UsageReport, ItError>>) =
        match &*got_usage {
            Some((month, outcome)) => (month.clone(), Some(outcome.clone())),
            None => (String::new(), None),
        };
    let usage_g = usage_grant(usage_outcome.as_ref());
    let (usage_value, usage_caption) = tile(view(usage_outcome.as_ref()), |page: &UsageReport| {
        (page.items.len(), false)
    });
    let usage_caption = match &usage_outcome {
        Some(Ok(page)) => {
            if page.measured {
                "Measured usage".to_owned()
            } else {
                "Pricing pending".to_owned()
            }
        }
        _ => usage_caption,
    };
    let got_directory = directory_r.read();
    let dir_g = directory_grant((*got_directory).as_ref());
    let (dir_value, dir_caption) = tile(view((*got_directory).as_ref()), |page: &DirectoryData| {
        (page.connections.len(), false)
    });
    let dir_caption = match &*got_directory {
        Some(Ok(page)) if page.can_manage => "Can manage directory".to_owned(),
        Some(Ok(_)) => "View only".to_owned(),
        _ => dir_caption,
    };
    let got_resources = resources_r.read();
    let res_g = resources_grant((*got_resources).as_ref());
    let (res_value, res_caption) = tile(view((*got_resources).as_ref()), |page: &ResourcesData| {
        (page.packages.len(), false)
    });
    let res_caption = match &*got_resources {
        Some(Ok(page)) => format!("{} active", page.active_count()),
        _ => res_caption,
    };
    let got_settings = settings_r.read();
    let set_g = settings_grant((*got_settings).as_ref());
    let (set_value, set_caption) = tile(view((*got_settings).as_ref()), |page: &SettingsData| {
        (page.mappings.len(), false)
    });
    let set_caption = match &*got_settings {
        Some(Ok(page)) if page.can_manage => "Can manage mappings".to_owned(),
        Some(Ok(_)) => "View only".to_owned(),
        _ => set_caption,
    };
    let ent_g = section_grant(
        Section::Entries,
        (*got_entries).as_ref(),
        (*got_assignments).as_ref(),
        (*got_agents).as_ref(),
        None,
    );
    let asg_g = section_grant(
        Section::Assignments,
        (*got_entries).as_ref(),
        (*got_assignments).as_ref(),
        (*got_agents).as_ref(),
        None,
    );
    let agt_g = section_grant(
        Section::Agents,
        (*got_entries).as_ref(),
        (*got_assignments).as_ref(),
        (*got_agents).as_ref(),
        None,
    );
    let got_snapshot = snapshot_r.read();
    let snap_g = section_grant(
        Section::AccessSetup,
        None,
        None,
        None,
        (*got_snapshot).as_ref(),
    );
    let usage_denied = usage_month.is_empty() || usage_g == Grant::Denied;
    let settled_home = (*got_entries).is_some()
        && (*got_assignments).is_some()
        && (*got_agents).is_some()
        && (*got_approvals).is_some()
        && (*got_ai).is_some()
        && (*got_notif).is_some()
        && (*got_exec).is_some()
        && (*got_ready).is_some()
        && (*got_usage).is_some()
        && (*got_snapshot).is_some()
        && (*got_directory).is_some()
        && (*got_resources).is_some()
        && (*got_settings).is_some();
    let none_open = settled_home
        && ent_g == Grant::Denied
        && asg_g == Grant::Denied
        && agt_g == Grant::Denied
        && snap_g == Grant::Denied
        && appr_grant == Grant::Denied
        && ai_g == Grant::Denied
        && notif_g == Grant::Denied
        && exec_g == Grant::Denied
        && ready_g == Grant::Denied
        && dir_g == Grant::Denied
        && res_g == Grant::Denied
        && set_g == Grant::Denied
        && usage_denied;
    let apv_retry = match &*got_approvals {
        Some(Err(error)) if section_retry(appr_grant) => Some(error_line(error)),
        _ => None,
    };
    let ai_retry = match &*got_ai {
        Some(Err(error)) if section_retry(ai_g) => Some(error_line(error)),
        _ => None,
    };
    let notif_retry = match &*got_notif {
        Some(Err(error)) if section_retry(notif_g) => Some(error_line(error)),
        _ => None,
    };
    let exec_retry = match &*got_exec {
        Some(Err(error)) if section_retry(exec_g) => Some(error_line(error)),
        _ => None,
    };
    let ready_retry = match &*got_ready {
        Some(Err(error)) if section_retry(ready_g) => Some(error_line(error)),
        _ => None,
    };
    let usage_retry = match &usage_outcome {
        Some(Err(error)) if !usage_month.is_empty() && section_retry(usage_g) => {
            Some(error_line(error))
        }
        _ => None,
    };
    let ent_retry = match &*got_entries {
        Some(Err(error)) if section_retry(ent_g) => Some(error_line(error)),
        _ => None,
    };
    let asg_retry = match &*got_assignments {
        Some(Err(error)) if section_retry(asg_g) => Some(error_line(error)),
        _ => None,
    };
    let agt_retry = match &*got_agents {
        Some(Err(error)) if section_retry(agt_g) => Some(error_line(error)),
        _ => None,
    };
    let snap_retry = match &*got_snapshot {
        Some(Err(error)) if section_retry(snap_g) => Some(error_line(error)),
        _ => None,
    };
    let dir_retry = match &*got_directory {
        Some(Err(error)) if section_retry(dir_g) => Some(error_line(error)),
        _ => None,
    };
    let res_retry = match &*got_resources {
        Some(Err(error)) if section_retry(res_g) => Some(error_line(error)),
        _ => None,
    };
    let set_retry = match &*got_settings {
        Some(Err(error)) if section_retry(set_g) => Some(error_line(error)),
        _ => None,
    };
    let retry_approvals = Callback::new(move |_: ()| {
        let mut r = approvals;
        r.restart();
    });
    let retry_ai = Callback::new(move |_: ()| {
        let mut r = ai_overview_r;
        r.restart();
    });
    let retry_notif = Callback::new(move |_: ()| {
        let mut r = notifications;
        r.restart();
    });
    let retry_exec = Callback::new(move |_: ()| {
        let mut r = executive;
        r.restart();
    });
    let retry_ready = Callback::new(move |_: ()| {
        let mut r = readiness;
        r.restart();
    });
    let retry_usage = Callback::new(move |_: ()| {
        let mut r = usage;
        r.restart();
    });
    let retry_entries = Callback::new(move |_: ()| {
        let mut r = entries;
        r.restart();
    });
    let retry_assignments = Callback::new(move |_: ()| {
        let mut r = assignments;
        r.restart();
    });
    let retry_agents = Callback::new(move |_: ()| {
        let mut r = agents;
        r.restart();
    });
    let retry_snapshot = Callback::new(move |_: ()| {
        let mut r = snapshot_r;
        r.restart();
    });
    let retry_directory = Callback::new(move |_: ()| {
        let mut r = directory_r;
        r.restart();
    });
    let retry_resources = Callback::new(move |_: ()| {
        let mut r = resources_r;
        r.restart();
    });
    let retry_settings = Callback::new(move |_: ()| {
        let mut r = settings_r;
        r.restart();
    });
    rsx! {
        div { class: "it-root it-admin-root",
            style { "{CSS}" }
            {head("Technology home", &holding_slug)}
            if settled_home {
            section { class: "it-tiles", aria_label: "Technology summary",
                if tile_open(ent_g) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Access entries" }
                        span { class: "it-tile-value", "{ent_value}" }
                        span { class: "it-tile-caption", "{ent_caption}" }
                    }
                }
                if tile_open(asg_g) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Assignments" }
                        span { class: "it-tile-value", "{asg_value}" }
                        span { class: "it-tile-caption", "{asg_caption}" }
                    }
                }
                if tile_open(dir_g) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Directory" }
                        span { class: "it-tile-value", "{dir_value}" }
                        span { class: "it-tile-caption", "{dir_caption}" }
                    }
                }
                if tile_open(res_g) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Resources" }
                        span { class: "it-tile-value", "{res_value}" }
                        span { class: "it-tile-caption", "{res_caption}" }
                    }
                }
                if tile_open(set_g) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Access settings" }
                        span { class: "it-tile-value", "{set_value}" }
                        span { class: "it-tile-caption", "{set_caption}" }
                    }
                }
                if tile_open(agt_g) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Agents" }
                        span { class: "it-tile-value", "{agt_value}" }
                        span { class: "it-tile-caption", "{agt_caption}" }
                    }
                }
                if tile_open(appr_grant) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Open approvals" }
                        span { class: "it-tile-value", "{apv_value}" }
                        span { class: "it-tile-caption", "{blocked_caption}" }
                    }
                }
                if tile_open(ai_g) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "AI providers" }
                        span { class: "it-tile-value", "{ai_value}" }
                        span { class: "it-tile-caption", "{ai_caption}" }
                    }
                }
                if tile_open(notif_g) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Notifications" }
                        span { class: "it-tile-value", "{notif_value}" }
                        span { class: "it-tile-caption", "{notif_caption}" }
                    }
                }
                if tile_open(exec_g) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Executive reports" }
                        span { class: "it-tile-value", "{exec_value}" }
                        span { class: "it-tile-caption", "{exec_caption}" }
                    }
                }
                if tile_open(ready_g) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Business readiness" }
                        span { class: "it-tile-value", "{ready_value}" }
                        span { class: "it-tile-caption", "{ready_caption}" }
                    }
                }
                if !usage_month.is_empty() && tile_open(usage_g) {
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Usage" }
                        span { class: "it-tile-value", "{usage_value}" }
                        span { class: "it-tile-caption", "{usage_caption}" }
                    }
                }
            }
            }
            if none_open {
                section { class: "it-card", aria_label: "Technology sections",
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No Technology sections are open to your access" }
                        p { class: "it-muted", "Ask a holding administrator if access to Technology administration is required." }
                    }
                }
            }
            if section_open(ent_g) {
                { EntryList(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = ent_retry.clone() {
                section { class: "it-card", aria_label: "Access entries", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_entries.call(()), "Try again" }
                }
            }
            if section_open(asg_g) {
                { AssignmentList(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = asg_retry.clone() {
                section { class: "it-card", aria_label: "Assignments", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_assignments.call(()), "Try again" }
                }
            }
            if section_open(dir_g) {
                { DirectorySection(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = dir_retry.clone() {
                section { class: "it-card", aria_label: "Directory", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_directory.call(()), "Try again" }
                }
            }
            if section_open(res_g) {
                { ResourcesSection(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = res_retry.clone() {
                section { class: "it-card", aria_label: "Resources", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_resources.call(()), "Try again" }
                }
            }
            if section_open(set_g) {
                { SettingsSection(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = set_retry.clone() {
                section { class: "it-card", aria_label: "Access settings", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_settings.call(()), "Try again" }
                }
            }
            if section_open(agt_g) {
                { AgentList(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = agt_retry.clone() {
                section { class: "it-card", aria_label: "Agents", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_agents.call(()), "Try again" }
                }
            }
            if section_open(snap_g) {
                { AccessSetup(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = snap_retry.clone() {
                section { class: "it-card", aria_label: "Access setup", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_snapshot.call(()), "Try again" }
                }
            }
            if section_open(appr_grant) {
                { ApprovalSection(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = apv_retry.clone() {
                section { class: "it-card", aria_label: "Approval administration", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_approvals.call(()), "Try again" }
                }
            }
            if section_open(ai_g) {
                { AiAdminSection(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = ai_retry.clone() {
                section { class: "it-card", aria_label: "AI providers", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_ai.call(()), "Try again" }
                }
            }
            if section_open(notif_g) {
                { NotificationsSection(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = notif_retry.clone() {
                section { class: "it-card", aria_label: "Notification settings", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_notif.call(()), "Try again" }
                }
            }
            if section_open(exec_g) {
                { ExecutiveSection(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = exec_retry.clone() {
                section { class: "it-card", aria_label: "Executive reports", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_exec.call(()), "Try again" }
                }
            }
            if section_open(ready_g) {
                { ReadinessSection(port.clone(), holding_slug.clone()) }
            }
            if let Some(text) = ready_retry.clone() {
                section { class: "it-card", aria_label: "Business readiness", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_ready.call(()), "Try again" }
                }
            }
            if section_open(usage_g) && !usage_month.is_empty() {
                { UsageSection(port.clone(), holding_slug.clone(), usage_month.clone()) }
            }
            if let Some(text) = usage_retry.clone() {
                section { class: "it-card", aria_label: "Usage and cost details", role: "alert",
                    p { class: "it-error", "{text}" }
                    button { class: "it-btn it-btn-ghost", onclick: move |_| retry_usage.call(()), "Try again" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "it-empty",
            p { class: "it-empty-title", "{title}" }
            p { class: "it-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn EntryList(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    rsx! {
        div { key: "{key}",
            EntryListBody { port: PortHandle(port), holding_slug: holding_slug }
        }
    }
}

#[allow(non_snake_case)]
#[component]
fn EntryListBody(port: PortHandle, holding_slug: String) -> Element {
    let port = port.0;
    let first = port.clone();
    let mut wanted = use_signal(|| 1usize);
    let list: Resource<Result<EntryPage, ItError>> = use_resource(move || {
        let p = first.clone();
        async move {
            let pages = *wanted.read();
            let mut items: Vec<Entry> = Vec::new();
            let mut cursor: Option<String> = None;
            let mut total: i64 = 0;
            for _ in 0..pages {
                let page = p.list_entries(cursor.as_deref()).await?;
                total = page.total;
                cursor = page.next_cursor.clone();
                items.extend(page.items);
                if cursor.is_none() {
                    break;
                }
            }
            Ok(EntryPage {
                items,
                total,
                next_cursor: cursor,
            })
        }
    });
    let mut shown = use_signal(|| None::<EntryPage>);
    let mut picked = use_signal(|| None::<String>);
    use_effect(move || {
        let got = list.read();
        match &*got {
            Some(Ok(page)) => shown.set(Some(page.clone())),
            Some(Err(error)) if list_blocked(error) => {
                shown.set(None);
                picked.set(None);
            }
            _ => {}
        }
    });
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            match picked.read().clone() {
                Some(id) => Some((id.clone(), p.get_entry(&id).await)),
                None => None,
            }
        }
    });
    let mut query = use_signal(String::new);
    let got_list = list.read();
    let busy = (*got_list).is_none();
    let load_error = match &*got_list {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let blocked = load_error.as_ref().is_some_and(list_blocked);
    let page_now = if blocked {
        None
    } else {
        shown.read().clone()
    };
    let query_text = query.read().clone();
    let rows: Vec<Row> = page_now
        .as_ref()
        .map(|page| {
            visible_entries(page, &query_text)
                .into_iter()
                .map(entry_row)
                .collect()
        })
        .unwrap_or_default();
    let loaded = page_now.as_ref().map(|page| page.items.len()).unwrap_or(0);
    let total = page_now.as_ref().map(|page| page.total).unwrap_or(0);
    let has_more = page_now
        .as_ref()
        .map(|page| page.next_cursor.is_some())
        .unwrap_or(false);
    let want = if blocked {
        None
    } else {
        picked.read().clone()
    };
    let got_record = record.read();
    let record_now = scoped_record(&*got_record, &want);
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let load_more = Callback::new(move |_: ()| {
        let next = *wanted.read() + 1;
        wanted.set(next);
        let mut r = list;
        r.restart();
    });
    let clear_query = Callback::new(move |_: ()| {
        query.set(String::new());
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Access entries", &holding_slug)}
            section { class: "it-card", aria_label: "Access entries",
                h2 { class: "it-h2", "Access entries" }
                if page_now.is_some() {
                    div { class: "it-search",
                        label { class: "it-search-label", for: "it-entry-filter", "Filter loaded entries" }
                        input {
                            id: "it-entry-filter",
                            class: "it-search-input",
                            r#type: "search",
                            value: "{query_text}",
                            placeholder: "Name, email, kind or status",
                            aria_label: "Filter loaded entries",
                            oninput: move |evt| query.set(evt.value()),
                        }
                        if !query_text.is_empty() {
                            button {
                                class: "it-btn it-btn-ghost",
                                onclick: move |_| clear_query.call(()),
                                "Clear filter"
                            }
                        }
                    }
                }
                if page_now.is_none() && busy {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &load_error {
                    {fail_block(error, retry_list)}
                }
                if page_now.is_some() && rows.is_empty() && query_text.is_empty() {
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No access entries yet" }
                        p { class: "it-muted", "People, accounts and directory groups will appear here as soon as they arrive." }
                    }
                }
                if page_now.is_some() && rows.is_empty() && !query_text.is_empty() {
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No loaded entries match your filter" }
                        p { class: "it-muted", "Try a different name, email, kind or status, or load more entries." }
                        button {
                            class: "it-btn it-btn-ghost",
                            onclick: move |_| query.set(String::new()),
                            "Clear filter"
                        }
                    }
                }
                div { class: "it-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "it-row it-row-active" } else { "it-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                let same = picked.read().as_ref() == Some(&row.id);
                                let mut p = picked;
                                p.set(if same { None } else { Some(row.id.clone()) });
                            },
                            span {
                                span { class: "it-row-title", "{row.title}" }
                                span { class: "it-row-sub", "{row.sub}" }
                            }
                            span { class: "it-row-amount", "{row.tag}" }
                        }
                    }
                }
                if page_now.is_some() {
                    p { class: "it-muted", "Showing {loaded} of {total} entries" }
                    if has_more {
                        button {
                            class: "it-btn it-btn-ghost",
                            disabled: busy,
                            onclick: move |_| load_more.call(()),
                            if busy { "Loading…" }
                            if !busy { "Load more entries" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "it-card", aria_label: "Access entry record",
                    h2 { class: "it-h2", "Entry {id}" }
                    match view(record_now.as_ref()) {
                        View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => {
                            if detail.entry.id == *id {
                                rsx! { EntryDetailView { port: PortHandle(port.clone()), detail: detail.clone() } }
                            } else {
                                fail_block(&ItError::Unavailable("malformed entry record".to_owned()), retry_record)
                            }
                        }
                        View::Ready(None) => not_found("Entry not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn EntryRecord(port: Arc<dyn ItPort>, holding_slug: String, id: String) -> Element {
    let key = format!("{}\u{1f}{}", scope_key(&port, &holding_slug), id);
    rsx! {
        div { key: "{key}",
            EntryRecordBody { port: PortHandle(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[allow(non_snake_case)]
#[component]
fn EntryRecordBody(port: PortHandle, holding_slug: String, id: String) -> Element {
    let port = port.0;
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_entry(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Access entry", &holding_slug)}
            section { class: "it-card", aria_label: "Access entry record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => {
                        if detail.entry.id == id {
                            rsx! { EntryDetailView { port: PortHandle(port.clone()), detail: detail.clone() } }
                        } else {
                            fail_block(&ItError::Unavailable("malformed entry record".to_owned()), retry)
                        }
                    }
                    View::Ready(None) => not_found("Entry not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssignmentList(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    rsx! {
        div { key: "{key}",
            AssignmentListBody { port: PortHandle(port), holding_slug: holding_slug }
        }
    }
}

#[allow(non_snake_case)]
#[component]
fn AssignmentListBody(port: PortHandle, holding_slug: String) -> Element {
    let port = port.0;
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_assignments().await }
    });
    let picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            match picked.read().clone() {
                Some(id) => Some((id.clone(), p.get_assignment(&id).await)),
                None => None,
            }
        }
    });
    let attempt = use_signal(|| None::<RevokeAttempt>);
    let reason = use_signal(String::new);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<ItError>);
    let third = port.clone();
    let trans = use_resource(move || {
        let p = third.clone();
        async move {
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.revoke_assignment(&a.assignment, &a.reason, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        if picked.read().as_ref() != Some(&current.assignment.id) {
            return;
        }
        let outcome = (*trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(()) => {
                let mut m = notice;
                m.set(Some("Revoked. This assignment is now inactive.".to_owned()));
                let mut r = reason;
                r.set(String::new());
                let mut rec = record;
                rec.restart();
                let mut lst = list;
                lst.restart();
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        let revoked = matches!(&*list.read(), Some(Err(error)) if grant_revoked(error));
        if !revoked || picked.read().is_none() {
            return;
        }
        let mut p = picked;
        p.set(None);
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (assignment_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let list_revoked = list_error.as_ref().is_some_and(grant_revoked);
    let want = if list_revoked {
        None
    } else {
        picked.read().clone()
    };
    let got_record = record.read();
    let record_now = scoped_record(&*got_record, &want);
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let busy = (*attempt.read()).is_some();
    let check_revoke = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
        let mut rec = record;
        rec.restart();
        let mut lst = list;
        lst.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Assignments", &holding_slug)}
            section { class: "it-card", aria_label: "Assignments",
                h2 { class: "it-h2", "Assignments" }
                if waiting {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No assignments yet" }
                        p { class: "it-muted", "Role assignments will appear here as soon as they arrive." }
                    }
                }
                div { class: "it-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "it-row it-row-active" } else { "it-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                let same = picked.read().as_ref() == Some(&row.id);
                                if same && attempt.read().is_some() {
                                    return;
                                }
                                let mut p = picked;
                                p.set(if same { None } else { Some(row.id.clone()) });
                                let mut a = attempt;
                                a.set(None);
                                let mut f = failed;
                                f.set(None);
                                let mut m = notice;
                                m.set(None);
                            },
                            span {
                                span { class: "it-row-title", "{row.title}" }
                                span { class: "it-row-sub", "{row.sub}" }
                            }
                            span { class: "it-row-amount", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "it-card", aria_label: "Assignment record",
                    h2 { class: "it-h2", "Assignment {id}" }
                    match view(record_now.as_ref()) {
                        View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(assignment)) => {
                            match picked_assignment(id, Some(assignment)) {
                                Some(shown) => assignment_panel(shown, reason, attempt, notice, failed, busy, check_revoke),
                                None => fail_block(&ItError::Unavailable("malformed assignment record".to_owned()), retry_record),
                            }
                        }
                        View::Ready(None) => not_found("Assignment not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssignmentRecord(port: Arc<dyn ItPort>, holding_slug: String, id: String) -> Element {
    let key = format!("{}\u{1f}{}", scope_key(&port, &holding_slug), id);
    rsx! {
        div { key: "{key}",
            AssignmentRecordBody { port: PortHandle(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[allow(non_snake_case)]
#[component]
fn AssignmentRecordBody(port: PortHandle, holding_slug: String, id: String) -> Element {
    let port = port.0;
    let stamp_now = format!("{}\u{1f}{}", scope_key(&port, &holding_slug), id);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            if want.is_empty() {
                Some((stamp, Ok(None)))
            } else {
                Some((stamp, p.get_assignment(&want).await))
            }
        }
    });
    let attempt = use_signal(|| None::<RevokeAttempt>);
    let reason = use_signal(String::new);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<ItError>);
    let second = port.clone();
    let trans = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    (stamp, a.key.clone()),
                    p.revoke_assignment(&a.assignment, &a.reason, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let stamp = live_stamp.read().clone();
        let outcome = (*trans.read()).clone();
        let Some(Some(((came_stamp, came_key), result))) = outcome else {
            return;
        };
        if came_stamp != stamp || came_key != current.key {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(()) => {
                let mut m = notice;
                m.set(Some("Revoked. This assignment is now inactive.".to_owned()));
                let mut r = reason;
                r.set(String::new());
                let mut rec = record;
                rec.restart();
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let got = record.read();
    let record_now = scoped_record(&*got, &Some(stamp_now.clone()));
    let busy = (*attempt.read()).is_some();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let check_revoke = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
        let mut rec = record;
        rec.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Assignment", &holding_slug)}
            section { class: "it-card", aria_label: "Assignment record",
                match view(record_now.as_ref()) {
                    View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(assignment)) => {
                        match picked_assignment(&id, Some(assignment)) {
                            Some(shown) => assignment_panel(shown, reason, attempt, notice, failed, busy, check_revoke),
                            None => fail_block(&ItError::Unavailable("malformed assignment record".to_owned()), retry),
                        }
                    }
                    View::Ready(None) => not_found("Assignment not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AgentList(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    rsx! {
        div { key: "{key}",
            AgentListBody { port: PortHandle(port), holding_slug: holding_slug }
        }
    }
}

#[allow(non_snake_case)]
#[component]
fn AgentListBody(port: PortHandle, holding_slug: String) -> Element {
    let port = port.0;
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_agents().await }
    });
    let mut kind = use_signal(|| AgentKind::Version);
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let k = *kind.read();
            match picked.read().clone() {
                Some(id) => Some(((k, id.clone()), p.get_agent_record(k, &id).await)),
                None => None,
            }
        }
    });
    let revoke_attempt = use_signal(|| None::<AgentRevokeAttempt>);
    let revoke_reason = use_signal(String::new);
    let revoke_notice = use_signal(|| None::<String>);
    let revoke_failed = use_signal(|| None::<ItError>);
    let third = port.clone();
    let revoke_trans = use_resource(move || {
        let p = third.clone();
        async move {
            let a = revoke_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.revoke_agent_assignment(&a.assign, &a.reason, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = revoke_attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        if *kind.read() != AgentKind::Assignment
            || picked.read().as_ref() != Some(&current.assign.id)
        {
            return;
        }
        let outcome = (*revoke_trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = revoke_attempt;
        a.set(None);
        match result {
            Ok(()) => {
                let mut m = revoke_notice;
                m.set(Some(
                    "Revoked. This agent assignment is now revoked.".to_owned(),
                ));
                let mut r = revoke_reason;
                r.set(String::new());
                let mut rec = record;
                rec.restart();
                let mut lst = list;
                lst.restart();
            }
            Err(error) => {
                let mut f = revoke_failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        let revoked = matches!(&*list.read(), Some(Err(error)) if grant_revoked(error));
        if !revoked || picked.read().is_none() {
            return;
        }
        let mut p = picked;
        p.set(None);
        let mut a = revoke_attempt;
        a.set(None);
        let mut f = revoke_failed;
        f.set(None);
        let mut m = revoke_notice;
        m.set(None);
    });
    let revoke_busy = revoke_attempt
        .read()
        .as_ref()
        .is_some_and(|a| picked.read().as_ref() == Some(&a.assign.id));
    let got_list = list.read();
    let page_now = match &*got_list {
        Some(Ok(page)) => Some(page.clone()),
        _ => None,
    };
    let load_error = match &*got_list {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let busy = (*got_list).is_none();
    let kind_now = *kind.read();
    let query_text = query.read().clone();
    let rows: Vec<Row> = page_now
        .as_ref()
        .map(|page| visible_agent_rows(kind_now, page, &query_text))
        .unwrap_or_default();
    let list_revoked = load_error.as_ref().is_some_and(grant_revoked);
    let want = if list_revoked {
        None
    } else {
        picked.read().clone()
    };
    let got_record = record.read();
    let want_key = want.as_ref().map(|id| (kind_now, id.clone()));
    let record_now = scoped_record(&*got_record, &want_key);
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let clear_query = Callback::new(move |_: ()| {
        query.set(String::new());
    });
    let check_revoke_agent = Callback::new(move |_: ()| {
        let mut f = revoke_failed;
        f.set(None);
        let mut m = revoke_notice;
        m.set(None);
        let mut rec = record;
        rec.restart();
        let mut lst = list;
        lst.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Agents", &holding_slug)}
            section { class: "it-card", aria_label: "Admin agents",
                h2 { class: "it-h2", "Admin agents" }
                p { class: "it-muted", "Versions, pools, assignments, invocations and sessions in this workspace. Prompt content is not shown." }
                div { class: "it-nav", role: "group", aria_label: "Agent record kind",
                    for k in AgentKind::ALL {
                        {
                            let count = page_now.as_ref().map(|page| page.count(k)).unwrap_or(0);
                            rsx! {
                                button {
                                    key: "{k.segment()}",
                                    class: if k == kind_now { "it-tab it-tab-active" } else { "it-tab" },
                                    aria_pressed: if k == kind_now { "true" } else { "false" },
                                    onclick: move |_| {
                                        kind.set(k);
                                        picked.set(None);
                                        let mut a = revoke_attempt;
                                        a.set(None);
                                        let mut f = revoke_failed;
                                        f.set(None);
                                        let mut m = revoke_notice;
                                        m.set(None);
                                    },
                                    "{k.plural()} ({count})"
                                }
                            }
                        }
                    }
                }
                if page_now.is_some() {
                    div { class: "it-search",
                        label { class: "it-search-label", for: "it-agent-filter", "Filter loaded records" }
                        input {
                            id: "it-agent-filter",
                            class: "it-search-input",
                            r#type: "search",
                            value: "{query_text}",
                            placeholder: "Name, user, pool or status",
                            aria_label: "Filter loaded agent records",
                            oninput: move |evt| query.set(evt.value()),
                        }
                        if !query_text.is_empty() {
                            button {
                                class: "it-btn it-btn-ghost",
                                onclick: move |_| clear_query.call(()),
                                "Clear filter"
                            }
                        }
                    }
                }
                if page_now.is_none() && busy {
                    p { class: "it-muted", "Loading\u{2026}" }
                }
                if let Some(error) = &load_error {
                    { fail_block(error, retry_list) }
                }
                if page_now.is_some() && rows.is_empty() && query_text.is_empty() {
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No {kind_now.plural()} yet" }
                        p { class: "it-muted", "Records in this workspace will appear here as soon as they arrive." }
                    }
                }
                if page_now.is_some() && rows.is_empty() && !query_text.is_empty() {
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No loaded records match your filter" }
                        p { class: "it-muted", "Try a different name, user, pool or status." }
                        button {
                            class: "it-btn it-btn-ghost",
                            onclick: move |_| query.set(String::new()),
                            "Clear filter"
                        }
                    }
                }
                div { class: "it-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "it-row it-row-active" } else { "it-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                let same = picked.read().as_ref() == Some(&row.id);
                                if same && revoke_attempt.read().is_some() {
                                    return;
                                }
                                let mut p = picked;
                                p.set(if same { None } else { Some(row.id.clone()) });
                                let mut a = revoke_attempt;
                                a.set(None);
                                let mut f = revoke_failed;
                                f.set(None);
                                let mut m = revoke_notice;
                                m.set(None);
                            },
                            span {
                                span { class: "it-row-title", "{row.title}" }
                                span { class: "it-row-sub", "{row.sub}" }
                            }
                            span { class: "it-row-amount", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "it-card", aria_label: "Agent record",
                    h2 { class: "it-h2", "{kind_now.label()} {id}" }
                    match view(record_now.as_ref()) {
                        View::Wait => rsx! { p { class: "it-muted", "Loading\u{2026}" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => {
                            match picked_agent(kind_now, id, Some(detail)) {
                                Some(shown) => rsx! {
                                    { agent_detail_view(shown) }
                                    if let AgentDetail::Assignment(assign) = shown {
                                        { agent_revoke_panel(assign, revoke_reason, revoke_attempt, revoke_notice, revoke_failed, revoke_busy, check_revoke_agent) }
                                    }
                                },
                                None => fail_block(&ItError::Unavailable("malformed agent record".to_owned()), retry_record),
                            }
                        },
                        View::Ready(None) => not_found("Agent record not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AgentRecord(
    port: Arc<dyn ItPort>,
    holding_slug: String,
    kind: String,
    id: String,
) -> Element {
    let key = format!("{}\u{1f}{}\u{1f}{}", scope_key(&port, &holding_slug), kind, id);
    rsx! {
        div { key: "{key}",
            AgentRecordBody { port: PortHandle(port), holding_slug: holding_slug, kind: kind, id: id }
        }
    }
}

#[allow(non_snake_case)]
#[component]
fn AgentRecordBody(
    port: PortHandle,
    holding_slug: String,
    kind: String,
    id: String,
) -> Element {
    let port = port.0;
    let parsed = AgentKind::parse(&kind).filter(|_| crate::port::agent_id_ok(&id));
    let first = port.clone();
    let want_kind = parsed;
    let want_id = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want_id = want_id.clone();
        async move {
            match want_kind {
                Some(k) if crate::port::agent_id_ok(&want_id) => {
                    p.get_agent_record(k, &want_id).await
                }
                _ => Ok(None),
            }
        }
    });
    let revoke_attempt = use_signal(|| None::<AgentRevokeAttempt>);
    let revoke_reason = use_signal(String::new);
    let revoke_notice = use_signal(|| None::<String>);
    let revoke_failed = use_signal(|| None::<ItError>);
    let second = port.clone();
    let revoke_trans = use_resource(move || {
        let p = second.clone();
        async move {
            let a = revoke_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.revoke_agent_assignment(&a.assign, &a.reason, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = revoke_attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*revoke_trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = revoke_attempt;
        a.set(None);
        match result {
            Ok(()) => {
                let mut m = revoke_notice;
                m.set(Some(
                    "Revoked. This agent assignment is now revoked.".to_owned(),
                ));
                let mut r = revoke_reason;
                r.set(String::new());
                let mut rec = record;
                rec.restart();
            }
            Err(error) => {
                let mut f = revoke_failed;
                f.set(Some(error));
            }
        }
    });
    let got = record.read();
    let revoke_busy = (*revoke_attempt.read()).is_some();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let check_revoke_agent = Callback::new(move |_: ()| {
        let mut f = revoke_failed;
        f.set(None);
        let mut m = revoke_notice;
        m.set(None);
        let mut rec = record;
        rec.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            { head("Agent record", &holding_slug) }
            section { class: "it-card", aria_label: "Agent record",
                if let Some(k) = parsed {
                    h2 { class: "it-h2", "{k.label()} {id}" }
                    match view((*got).as_ref()) {
                        View::Wait => rsx! { p { class: "it-muted", "Loading\u{2026}" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(Some(detail)) => {
                            match picked_agent(k, &id, Some(detail)) {
                                Some(shown) => rsx! {
                                    { agent_detail_view(shown) }
                                    if let AgentDetail::Assignment(assign) = shown {
                                        { agent_revoke_panel(assign, revoke_reason, revoke_attempt, revoke_notice, revoke_failed, revoke_busy, check_revoke_agent) }
                                    }
                                },
                                None => fail_block(&ItError::Unavailable("malformed agent record".to_owned()), retry),
                            }
                        },
                        View::Ready(None) => not_found("Agent record not found"),
                    }
                } else {
                    div { class: "it-empty",
                        p { class: "it-empty-title", "Choose a valid agent record" }
                        p { class: "it-muted", "Use an agent version, pool, assignment, invocation or session record." }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldApply {
    pub token: String,
    pub key: String,
}

pub fn apply_blocked(attempt: &Option<HeldApply>, failed: &Option<ItError>) -> bool {
    attempt.is_some() || failed.is_some()
}

pub fn apply_replayable(failed: &Option<ItError>, held: &Option<HeldApply>) -> bool {
    held.is_some() && failed.as_ref().is_some_and(write_uncertain)
}

fn toggle_in(list: &mut Vec<String>, id: &str) {
    if list.iter().any(|item| item == id) {
        list.retain(|item| item != id);
    } else {
        list.push(id.to_owned());
    }
}

fn review_box(
    stage: Signal<Option<AccessPreview>>,
    preview_failed: Signal<Option<ItError>>,
    held: Signal<Option<HeldApply>>,
    attempt: Signal<Option<HeldApply>>,
    apply_failed: Signal<Option<ItError>>,
    notice: Signal<Option<String>>,
    key_error: Signal<Option<String>>,
    preview_busy: bool,
    apply_busy: bool,
    retry_preview: Callback<()>,
    check_apply: Callback<()>,
    cancel_preview: Callback<()>,
) -> Element {
    let staged = stage.read().clone();
    let got_preview_failed = preview_failed.read().clone();
    let got_apply_failed = apply_failed.read().clone();
    let got_held = held.read().clone();
    let replay = apply_replayable(&got_apply_failed, &got_held);
    let got_notice = notice.read().clone();
    let got_key_error = key_error.read().clone();
    rsx! {
        if preview_busy {
            p { class: "it-muted", role: "status", "Reviewing…" }
        }
        if let Some(review) = &staged {
            div { class: "it-review",
                p { class: "it-muted", "{review.summary}" }
                if review.summary.is_empty() {
                    p { class: "it-muted", "Reviewed change is ready to apply." }
                }
                if review.expires_at > 0 {
                    p { class: "it-muted", "Review expires {format_millis(review.expires_at)}. Applying confirms this exact change." }
                }
                div { class: "it-action-row",
                    button {
                        class: "it-btn",
                        disabled: apply_busy || (got_apply_failed.is_some() && !replay),
                        onclick: move |_| {
                            let attempt_now = attempt.read().clone();
                            if attempt_now.is_some() {
                                return;
                            }
                            let failed_now = apply_failed.read().clone();
                            if failed_now.as_ref().is_some_and(write_uncertain) {
                                let Some(held_now) = held.read().clone() else {
                                    return;
                                };
                                let mut a = attempt;
                                a.set(Some(held_now));
                                let mut f = apply_failed;
                                f.set(None);
                                return;
                            }
                            if apply_blocked(&attempt_now, &failed_now) {
                                return;
                            }
                            let Some(current) = stage.read().clone() else {
                                return;
                            };
                            match access_apply_key() {
                                Some(key) => {
                                    let held_now = HeldApply {
                                        token: current.token.clone(),
                                        key,
                                    };
                                    let mut h = held;
                                    h.set(Some(held_now.clone()));
                                    let mut a = attempt;
                                    a.set(Some(held_now));
                                    let mut f = apply_failed;
                                    f.set(None);
                                    let mut k = key_error;
                                    k.set(None);
                                }
                                None => {
                                    let mut k = key_error;
                                    k.set(Some(
                                        "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                    ));
                                }
                            }
                        },
                        {if replay { "Retry this change" } else { "Apply this change" }}
                    }
                    button {
                        class: "it-btn it-btn-ghost",
                        disabled: apply_busy
                            || got_apply_failed.as_ref().is_some_and(write_locked),
                        onclick: move |_| cancel_preview.call(()),
                        "Cancel review"
                    }
                }
            }
        }
        if apply_busy {
            p { class: "it-muted", role: "status", "Applying…" }
        }
        if let Some(text) = &got_notice {
            p { class: "it-done", role: "status", "{text}" }
        }
        if let Some(error) = &got_key_error {
            p { class: "it-error", role: "alert", "{error}" }
        }
        if let Some(error) = &got_preview_failed {
            { preview_fail_block(error, retry_preview, check_apply.clone()) }
        }
        if let Some(error) = &got_apply_failed {
            { write_fail_block(error, check_apply, replay) }
        }
    }
}

fn role_setup_panel(
    snapshot: &AccessSnapshot,
    name: Signal<String>,
    perms: Signal<Vec<String>>,
    scopes: Signal<Vec<String>>,
    reason: Signal<String>,
    edit_role: Option<Signal<String>>,
    change: Signal<Option<Value>>,
    marker: Signal<Option<String>>,
    stage: Signal<Option<AccessPreview>>,
    preview_failed: Signal<Option<ItError>>,
    held: Signal<Option<HeldApply>>,
    attempt: Signal<Option<HeldApply>>,
    apply_failed: Signal<Option<ItError>>,
    notice: Signal<Option<String>>,
    key_error: Signal<Option<String>>,
    reload: Callback<()>,
) -> Element {
    let snap_click = snapshot.clone();
    let touch = Callback::new(move |_: ()| {
        if apply_failed.read().as_ref().is_some_and(write_uncertain) {
            return;
        }
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
        let mut n = notice;
        n.set(None);
        let mut k = key_error;
        k.set(None);
    });
    let retry_preview = Callback::new(move |_: ()| {
        let Some(held_change) = change.read().clone() else {
            return;
        };
        let mut f = preview_failed;
        f.set(None);
        let mut m = marker;
        m.set(Some(held_change.to_string()));
    });
    let check_apply = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
        reload.call(());
    });
    let cancel_preview = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
    });
    let preview_busy = marker.read().is_some();
    let apply_busy = attempt.read().is_some();
    let apply_error = apply_failed.read().clone();
    let locked = apply_error.as_ref().is_some_and(write_locked);
    let busy = preview_busy || apply_busy || locked;
    let name_text = name.read().clone();
    let perms_now = perms.read().clone();
    let scopes_now = scopes.read().clone();
    let reason_text = reason.read().clone();
    let is_edit = edit_role.is_some();
    let edit_text = match edit_role {
        Some(selected) => selected.read().clone(),
        None => String::new(),
    };
    let can_review = match edit_role {
        Some(selected) => new_role_edit_change(
            snapshot,
            &selected.read(),
            &name_text,
            &perms_now,
            &scopes_now,
            &reason_text,
        )
        .is_some(),
        None => {
            new_role_change(snapshot, &name_text, &perms_now, &scopes_now, &reason_text).is_some()
        }
    };
    let editable_rows: Vec<(String, String)> = snapshot
        .roles
        .iter()
        .filter(|row| role_editable(row))
        .map(|row| (row.id.clone(), row.name.clone()))
        .collect();
    let reason_placeholder = if is_edit {
        "Why is this role being changed?"
    } else {
        "Why is this role being created?"
    };
    let role_note = if is_edit {
        "A reason of 3 to 1,000 characters is required. Editing roles needs iam.roles.manage access. Review shows the exact change before it is applied."
    } else {
        "A reason of 3 to 1,000 characters is required. Creating roles needs iam.roles.manage access."
    };
    let review_label = if is_edit {
        "Review role change"
    } else {
        "Review role"
    };
    let snap_edit = snapshot.clone();
    let permission_rows: Vec<(String, String)> = snapshot
        .permissions
        .iter()
        .map(|permission| (permission.id.clone(), permission.label.clone()))
        .collect();
    rsx! {
        div {
            if is_edit {
                label { class: "it-form-label",
                    "Custom role to edit"
                    select {
                        class: "it-select",
                        value: "{edit_text}",
                        aria_label: "Custom role to edit",
                        disabled: busy,
                        onchange: move |evt| {
                            touch.call(());
                            let picked = evt.value();
                            if let Some(selected) = edit_role {
                                let mut sel = selected;
                                sel.set(picked.clone());
                            }
                            let mut r = reason;
                            r.set(String::new());
                            match snap_edit.roles.iter().find(|row| row.id == picked) {
                                Some(role) if role_editable(role) => {
                                    let mut n = name;
                                    n.set(role.name.clone());
                                    let mut pp = perms;
                                    pp.set(
                                        role.permissions
                                            .iter()
                                            .filter(|permission| {
                                                permission_available(&snap_edit, permission.as_str())
                                            })
                                            .cloned()
                                            .collect(),
                                    );
                                    let mut sc = scopes;
                                    sc.set(
                                        role.scopes
                                            .iter()
                                            .filter(|scope| SCOPE_KINDS.contains(&scope.as_str()))
                                            .cloned()
                                            .collect(),
                                    );
                                }
                                _ => {
                                    let mut n = name;
                                    n.set(String::new());
                                    let mut pp = perms;
                                    pp.set(Vec::new());
                                    let mut sc = scopes;
                                    sc.set(Vec::new());
                                }
                            }
                        },
                        option { value: "", "Choose a custom role" }
                        for (role_id, role_name) in editable_rows.clone() {
                            option { key: "{role_id}", value: "{role_id}", "{role_name}" }
                        }
                    }
                }
                if editable_rows.is_empty() {
                    p { class: "it-muted", "No custom roles in the access snapshot can be edited here. Built-in roles are never edited." }
                }
            }
            label { class: "it-form-label",
                "Role name"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{name_text}",
                    placeholder: "For example Support reader",
                    aria_label: "Role name",
                    disabled: busy,
                    oninput: move |evt| {
                        touch.call(());
                        let mut n = name;
                        n.set(evt.value());
                    },
                }
            }
            p { class: "it-form-label", "Permissions you can grant" }
            if permission_rows.is_empty() {
                p { class: "it-muted", "No permissions are available to grant on a role. Nothing can be prepared here." }
            }
            div {
                for (perm_id, perm_label) in permission_rows.clone() {
                    label { class: "it-check",
                        input {
                            r#type: "checkbox",
                            checked: perms_now.contains(&perm_id),
                            disabled: busy,
                            onclick: move |_| {
                                touch.call(());
                                let mut cur = perms.read().clone();
                                toggle_in(&mut cur, &perm_id);
                                let mut s = perms;
                                s.set(cur);
                            },
                        }
                        span { "{perm_label}" }
                    }
                }
            }
            p { class: "it-form-label", "Access scopes" }
            div {
                for kind in SCOPE_KINDS {
                    label { class: "it-check",
                        input {
                            r#type: "checkbox",
                            checked: scopes_now.iter().any(|scope| scope == kind),
                            disabled: busy,
                            onclick: move |_| {
                                touch.call(());
                                let mut cur = scopes.read().clone();
                                toggle_in(&mut cur, kind);
                                let mut s = scopes;
                                s.set(cur);
                            },
                        }
                        span { "{kind}" }
                    }
                }
            }
            label { class: "it-form-label",
                "Reason"
                textarea {
                    class: "it-search-input",
                    rows: "3",
                    value: "{reason_text}",
                    placeholder: "{reason_placeholder}",
                    aria_label: "Role reason",
                    disabled: busy,
                    oninput: move |evt| {
                        touch.call(());
                        let mut r = reason;
                        r.set(evt.value());
                    },
                }
            }
            p { class: "it-muted", "{role_note}" }
            div { class: "it-action-row",
                button {
                    class: "it-btn",
                    disabled: busy || !can_review,
                    onclick: move |_| {
                        let built_opt = match edit_role {
                            Some(selected) => new_role_edit_change(
                                &snap_click,
                                &selected.read(),
                                &name.read(),
                                &perms.read(),
                                &scopes.read(),
                                &reason.read(),
                            ),
                            None => new_role_change(
                                &snap_click,
                                &name.read(),
                                &perms.read(),
                                &scopes.read(),
                                &reason.read(),
                            ),
                        };
                        let Some(built) = built_opt else {
                            return;
                        };
                        let marker_text = built.to_string();
                        let mut c = change;
                        c.set(Some(built));
                        let mut s = stage;
                        s.set(None);
                        let mut pf = preview_failed;
                        pf.set(None);
                        let mut af = apply_failed;
                        af.set(None);
                        let mut n = notice;
                        n.set(None);
                        let mut k = key_error;
                        k.set(None);
                        let mut h = held;
                        h.set(None);
                        let mut m = marker;
                        m.set(Some(marker_text));
                    },
                    "{review_label}"
                }
            }
            { review_box(stage, preview_failed, held, attempt, apply_failed, notice, key_error, preview_busy, apply_busy, retry_preview, check_apply, cancel_preview) }
        }
    }
}

fn person_setup_panel(
    snapshot: &AccessSnapshot,
    name: Signal<String>,
    email: Signal<String>,
    reason: Signal<String>,
    change: Signal<Option<Value>>,
    marker: Signal<Option<String>>,
    stage: Signal<Option<AccessPreview>>,
    preview_failed: Signal<Option<ItError>>,
    held: Signal<Option<HeldApply>>,
    attempt: Signal<Option<HeldApply>>,
    apply_failed: Signal<Option<ItError>>,
    notice: Signal<Option<String>>,
    key_error: Signal<Option<String>>,
    reload: Callback<()>,
) -> Element {
    let snap_click = snapshot.clone();
    let touch = Callback::new(move |_: ()| {
        if apply_failed.read().as_ref().is_some_and(write_uncertain) {
            return;
        }
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
        let mut n = notice;
        n.set(None);
        let mut k = key_error;
        k.set(None);
    });
    let retry_preview = Callback::new(move |_: ()| {
        let Some(held_change) = change.read().clone() else {
            return;
        };
        let mut f = preview_failed;
        f.set(None);
        let mut m = marker;
        m.set(Some(held_change.to_string()));
    });
    let check_apply = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
        reload.call(());
    });
    let cancel_preview = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
    });
    let preview_busy = marker.read().is_some();
    let apply_busy = attempt.read().is_some();
    let apply_error = apply_failed.read().clone();
    let locked = apply_error.as_ref().is_some_and(write_locked);
    let busy = preview_busy || apply_busy || locked;
    let name_text = name.read().clone();
    let email_text = email.read().clone();
    let reason_text = reason.read().clone();
    let can_review = new_account_change(snapshot, &name_text, &email_text, &reason_text).is_some();
    rsx! {
        div {
            label { class: "it-form-label",
                "Person name"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{name_text}",
                    placeholder: "For example Ada Person",
                    aria_label: "Person name",
                    disabled: busy,
                    oninput: move |evt| {
                        touch.call(());
                        let mut n = name;
                        n.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "Email address"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{email_text}",
                    placeholder: "For example ada@example.test",
                    aria_label: "Email address",
                    disabled: busy,
                    oninput: move |evt| {
                        touch.call(());
                        let mut em = email;
                        em.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "Reason"
                textarea {
                    class: "it-search-input",
                    rows: "3",
                    value: "{reason_text}",
                    placeholder: "Why is this person being added?",
                    aria_label: "Person reason",
                    disabled: busy,
                    oninput: move |evt| {
                        touch.call(());
                        let mut r = reason;
                        r.set(evt.value());
                    },
                }
            }
            p { class: "it-muted", "A reason of 3 to 1,000 characters is required. Creating a person needs iam.access.apply access. The person is reviewed before it is created, and can then be used in an access request or invitation." }
            div { class: "it-action-row",
                button {
                    class: "it-btn",
                    disabled: busy || !can_review,
                    onclick: move |_| {
                        let Some(built) = new_account_change(
                            &snap_click,
                            &name.read(),
                            &email.read(),
                            &reason.read(),
                        ) else {
                            return;
                        };
                        let marker_text = built.to_string();
                        let mut c = change;
                        c.set(Some(built));
                        let mut s = stage;
                        s.set(None);
                        let mut pf = preview_failed;
                        pf.set(None);
                        let mut af = apply_failed;
                        af.set(None);
                        let mut n = notice;
                        n.set(None);
                        let mut k = key_error;
                        k.set(None);
                        let mut h = held;
                        h.set(None);
                        let mut m = marker;
                        m.set(Some(marker_text));
                    },
                    "Review person"
                }
            }
            { review_box(stage, preview_failed, held, attempt, apply_failed, notice, key_error, preview_busy, apply_busy, retry_preview, check_apply, cancel_preview) }
        }
    }
}

fn grant_setup_panel(
    snapshot: &AccessSnapshot,
    invite: bool,
    subject: Signal<String>,
    role: Signal<String>,
    scope: Signal<String>,
    node: Signal<String>,
    until: Signal<String>,
    reason: Signal<String>,
    change: Signal<Option<Value>>,
    marker: Signal<Option<String>>,
    stage: Signal<Option<AccessPreview>>,
    preview_failed: Signal<Option<ItError>>,
    held: Signal<Option<HeldApply>>,
    attempt: Signal<Option<HeldApply>>,
    apply_failed: Signal<Option<ItError>>,
    notice: Signal<Option<String>>,
    key_error: Signal<Option<String>>,
    reload: Callback<()>,
) -> Element {
    let snap_click = snapshot.clone();
    let touch = Callback::new(move |_: ()| {
        if apply_failed.read().as_ref().is_some_and(write_uncertain) {
            return;
        }
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
        let mut n = notice;
        n.set(None);
        let mut k = key_error;
        k.set(None);
    });
    let retry_preview = Callback::new(move |_: ()| {
        let Some(held_change) = change.read().clone() else {
            return;
        };
        let mut f = preview_failed;
        f.set(None);
        let mut m = marker;
        m.set(Some(held_change.to_string()));
    });
    let check_apply = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
        reload.call(());
    });
    let cancel_preview = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
    });
    let preview_busy = marker.read().is_some();
    let apply_busy = attempt.read().is_some();
    let apply_error = apply_failed.read().clone();
    let locked = apply_error.as_ref().is_some_and(write_locked);
    let busy = preview_busy || apply_busy || locked;
    let subject_text = subject.read().clone();
    let role_text = role.read().clone();
    let scope_text = scope.read().clone();
    let node_text = node.read().clone();
    let until_text = until.read().clone();
    let reason_text = reason.read().clone();
    let until_ms = parse_local_millis(&until_text).unwrap_or(0);
    let node_arg: Option<&str> = if node_text.is_empty() {
        None
    } else {
        Some(node_text.as_str())
    };
    let built_now = if invite {
        new_invite_change(
            snapshot,
            &subject_text,
            &role_text,
            &scope_text,
            node_arg,
            until_ms,
            &reason_text,
        )
    } else {
        new_grant_change(
            snapshot,
            &subject_text,
            &role_text,
            &scope_text,
            node_arg,
            until_ms,
            &reason_text,
        )
    };
    let can_review = built_now.is_some();
    let subject_rows: Vec<(String, String, bool)> = snapshot
        .subjects
        .iter()
        .filter(|row| {
            if invite {
                !row.has_user && !row.email.trim().is_empty()
            } else {
                true
            }
        })
        .map(|row| (row.id.clone(), row.name.clone(), row.has_user))
        .collect();
    let role_rows: Vec<(String, String)> = snapshot
        .roles
        .iter()
        .filter(|row| role_delegable(snapshot, row))
        .map(|row| (row.id.clone(), row.name.clone()))
        .collect();
    let unit_rows: Vec<(String, String)> = snapshot
        .units
        .iter()
        .filter(|unit| unit.kind == scope_text)
        .map(|unit| (unit.id.clone(), unit.name.clone()))
        .collect();
    let picked_subject = snapshot
        .subjects
        .iter()
        .find(|row| row.id == subject_text)
        .cloned();
    rsx! {
        label { class: "it-form-label",
            "Person"
            select {
                class: "it-select",
                value: "{subject_text}",
                aria_label: if invite { "Person to invite" } else { "Person for access" },
                disabled: busy,
                onchange: move |evt| {
                    touch.call(());
                    let mut s = subject;
                    s.set(evt.value());
                },
                option { value: "", "Choose person" }
                for (subject_id, subject_name, _) in subject_rows.clone() {
                    option { key: "{subject_id}", value: "{subject_id}", "{subject_name}" }
                }
            }
        }
        if picked_subject.as_ref().is_some_and(|row| !row.has_user) && !invite {
            p { class: "it-muted", "This person has no account yet, so access cannot be granted here. Use Invite person below." }
        }
        if picked_subject.as_ref().is_some_and(|row| row.has_user) && invite {
            p { class: "it-muted", "This person already has an account, so they cannot be invited here. Use Access request above." }
        }
        if subject_rows.is_empty() && invite {
            p { class: "it-muted", "No person without an account and with an email address is available to invite. Nothing can be prepared here." }
        }
        label { class: "it-form-label",
            "Role"
            select {
                class: "it-select",
                value: "{role_text}",
                aria_label: "Role to grant",
                disabled: busy,
                onchange: move |evt| {
                    touch.call(());
                    let mut r = role;
                    r.set(evt.value());
                },
                option { value: "", "Choose role" }
                for (role_id, role_name) in role_rows.clone() {
                    option { key: "{role_id}", value: "{role_id}", "{role_name}" }
                }
            }
        }
        if role_rows.is_empty() {
            p { class: "it-muted", "No role can be granted with your current access. Nothing can be prepared here." }
        }
        label { class: "it-form-label",
            "Scope"
            select {
                class: "it-select",
                value: "{scope_text}",
                aria_label: "Access scope",
                disabled: busy,
                onchange: move |evt| {
                    touch.call(());
                    let mut s = scope;
                    s.set(evt.value());
                    let mut n = node;
                    n.set(String::new());
                },
                for kind in SCOPE_KINDS {
                    option { key: "{kind}", value: "{kind}", "{kind}" }
                }
            }
        }
        if scope_text != "holding" {
            label { class: "it-form-label",
                "Scope place"
                select {
                    class: "it-select",
                    value: "{node_text}",
                    aria_label: "Scope place",
                    disabled: busy,
                    onchange: move |evt| {
                        touch.call(());
                        let mut n = node;
                        n.set(evt.value());
                    },
                    option { value: "", "Choose place" }
                    for (unit_id, unit_name) in unit_rows.clone() {
                        option { key: "{unit_id}", value: "{unit_id}", "{unit_name}" }
                    }
                }
            }
            if unit_rows.is_empty() {
                p { class: "it-muted", "No place is available for this scope. Nothing can be prepared here." }
            }
        }
        label { class: "it-form-label",
            "Access until"
            input {
                class: "it-search-input",
                r#type: "datetime-local",
                value: "{until_text}",
                aria_label: "Access until",
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut u = until;
                    u.set(evt.value());
                },
            }
        }
        if snapshot.authorizing_until > 0 {
            p { class: "it-muted", "Access can run no later than {format_millis(snapshot.authorizing_until)}." }
        }
        label { class: "it-form-label",
            "Reason"
            textarea {
                class: "it-search-input",
                rows: "3",
                value: "{reason_text}",
                placeholder: if invite { "Why is this person being invited?" } else { "Why is this access being requested?" },
                aria_label: if invite { "Invitation reason" } else { "Access reason" },
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut r = reason;
                    r.set(evt.value());
                },
            }
        }
        if invite {
            p { class: "it-muted", "A reason of 3 to 1,000 characters is required. Inviting needs iam.access.apply access. The person is invited to the email address on file." }
        }
        if !invite {
            p { class: "it-muted", "A reason of 3 to 1,000 characters is required. Granting access needs iam.access.apply access." }
        }
        div { class: "it-action-row",
            button {
                class: "it-btn",
                disabled: busy || !can_review,
                onclick: move |_| {
                    let node_now = node.read().clone();
                    let node_ref: Option<&str> = if node_now.is_empty() {
                        None
                    } else {
                        Some(node_now.as_str())
                    };
                    let until_now = parse_local_millis(&until.read()).unwrap_or(0);
                    let built_opt = if invite {
                        new_invite_change(
                            &snap_click,
                            &subject.read(),
                            &role.read(),
                            &scope.read(),
                            node_ref,
                            until_now,
                            &reason.read(),
                        )
                    } else {
                        new_grant_change(
                            &snap_click,
                            &subject.read(),
                            &role.read(),
                            &scope.read(),
                            node_ref,
                            until_now,
                            &reason.read(),
                        )
                    };
                    let Some(built) = built_opt else {
                        return;
                    };
                    let marker_text = built.to_string();
                    let mut c = change;
                    c.set(Some(built));
                    let mut s = stage;
                    s.set(None);
                    let mut pf = preview_failed;
                    pf.set(None);
                    let mut af = apply_failed;
                    af.set(None);
                    let mut n = notice;
                    n.set(None);
                    let mut k = key_error;
                    k.set(None);
                    let mut h = held;
                    h.set(None);
                    let mut m = marker;
                    m.set(Some(marker_text));
                },
                {if invite { "Review invitation" } else { "Review access request" }}
            }
        }
        { review_box(stage, preview_failed, held, attempt, apply_failed, notice, key_error, preview_busy, apply_busy, retry_preview, check_apply, cancel_preview) }
    }
}

#[allow(non_snake_case)]
pub fn AccessSetup(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    rsx! {
        div { key: "{key}",
            AccessSetupBody { port: PortHandle(port), holding_slug: holding_slug }
        }
    }
}

#[allow(non_snake_case)]
#[component]
fn AccessSetupBody(port: PortHandle, holding_slug: String) -> Element {
    let port = port.0;
    let first = port.clone();
    let snapshot_r = use_resource(move || {
        let p = first.clone();
        async move { p.get_access_snapshot().await }
    });
    let r_name = use_signal(String::new);
    let r_perms = use_signal(Vec::<String>::new);
    let r_scopes = use_signal(|| vec!["holding".to_owned()]);
    let r_reason = use_signal(String::new);
    let r_change = use_signal(|| None::<Value>);
    let r_marker = use_signal(|| None::<String>);
    let r_stage = use_signal(|| None::<AccessPreview>);
    let r_preview_failed = use_signal(|| None::<ItError>);
    let r_held = use_signal(|| None::<HeldApply>);
    let r_attempt = use_signal(|| None::<HeldApply>);
    let r_apply_failed = use_signal(|| None::<ItError>);
    let r_notice = use_signal(|| None::<String>);
    let r_key_error = use_signal(|| None::<String>);
    let r_preview_port = port.clone();
    let r_preview_r = use_resource(move || {
        let p = r_preview_port.clone();
        async move {
            let marker = r_marker.read().clone();
            match marker {
                Some(marker) => match r_change.read().clone() {
                    Some(change) => Some((marker, p.preview_access_change(&change).await)),
                    None => None,
                },
                None => None,
            }
        }
    });
    let r_apply_port = port.clone();
    let r_apply_r = use_resource(move || {
        let p = r_apply_port.clone();
        async move {
            let held_now = r_attempt.read().clone();
            match held_now {
                Some(held_now) => Some((
                    held_now.key.clone(),
                    p.apply_access_change(&held_now.token, &held_now.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(marker) = r_marker.read().clone() else {
            return;
        };
        let outcome = (*r_preview_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != marker {
            return;
        }
        let mut m = r_marker;
        m.set(None);
        match result {
            Ok(preview) => {
                let mut s = r_stage;
                s.set(Some(preview));
            }
            Err(error) => {
                let revoked = grant_revoked(&error);
                let mut f = r_preview_failed;
                f.set(Some(error));
                if revoked {
                    let mut snap = snapshot_r;
                    snap.restart();
                }
            }
        }
    });
    use_effect(move || {
        let spent = r_attempt.read().clone();
        let Some(spent) = spent else {
            return;
        };
        let outcome = (*r_apply_r.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != spent.key {
            return;
        }
        let mut a = r_attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let mut n = r_notice;
                n.set(Some(format!(
                    "Role created ({}). It is ready to grant access.",
                    receipt.id
                )));
                let mut s = r_stage;
                s.set(None);
                let mut c = r_change;
                c.set(None);
                let mut h = r_held;
                h.set(None);
                let mut nm = r_name;
                nm.set(String::new());
                let mut ps = r_perms;
                ps.set(Vec::new());
                let mut sc = r_scopes;
                sc.set(vec!["holding".to_owned()]);
                let mut rs = r_reason;
                rs.set(String::new());
                let mut snap = snapshot_r;
                snap.restart();
            }
            Err(error) => {
                let revoked = grant_revoked(&error);
                let mut f = r_apply_failed;
                f.set(Some(error));
                if revoked {
                    let mut snap = snapshot_r;
                    snap.restart();
                }
            }
        }
    });
    let g_subject = use_signal(String::new);
    let g_role = use_signal(String::new);
    let g_scope = use_signal(|| "holding".to_owned());
    let g_node = use_signal(String::new);
    let g_until = use_signal(String::new);
    let g_reason = use_signal(String::new);
    let g_change = use_signal(|| None::<Value>);
    let g_marker = use_signal(|| None::<String>);
    let g_stage = use_signal(|| None::<AccessPreview>);
    let g_preview_failed = use_signal(|| None::<ItError>);
    let g_held = use_signal(|| None::<HeldApply>);
    let g_attempt = use_signal(|| None::<HeldApply>);
    let g_apply_failed = use_signal(|| None::<ItError>);
    let g_notice = use_signal(|| None::<String>);
    let g_key_error = use_signal(|| None::<String>);
    let g_preview_port = port.clone();
    let g_preview_r = use_resource(move || {
        let p = g_preview_port.clone();
        async move {
            let marker = g_marker.read().clone();
            match marker {
                Some(marker) => match g_change.read().clone() {
                    Some(change) => Some((marker, p.preview_access_change(&change).await)),
                    None => None,
                },
                None => None,
            }
        }
    });
    let g_apply_port = port.clone();
    let g_apply_r = use_resource(move || {
        let p = g_apply_port.clone();
        async move {
            let held_now = g_attempt.read().clone();
            match held_now {
                Some(held_now) => Some((
                    held_now.key.clone(),
                    p.apply_access_change(&held_now.token, &held_now.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(marker) = g_marker.read().clone() else {
            return;
        };
        let outcome = (*g_preview_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != marker {
            return;
        }
        let mut m = g_marker;
        m.set(None);
        match result {
            Ok(preview) => {
                let mut s = g_stage;
                s.set(Some(preview));
            }
            Err(error) => {
                let revoked = grant_revoked(&error);
                let mut f = g_preview_failed;
                f.set(Some(error));
                if revoked {
                    let mut snap = snapshot_r;
                    snap.restart();
                }
            }
        }
    });
    use_effect(move || {
        let spent = g_attempt.read().clone();
        let Some(spent) = spent else {
            return;
        };
        let outcome = (*g_apply_r.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != spent.key {
            return;
        }
        let mut a = g_attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let text = match &receipt.assignment_id {
                    Some(assignment_id) => {
                        format!("Access granted. Assignment {assignment_id} is now active.")
                    }
                    None => "Access granted.".to_owned(),
                };
                let mut n = g_notice;
                n.set(Some(text));
                let mut s = g_stage;
                s.set(None);
                let mut c = g_change;
                c.set(None);
                let mut h = g_held;
                h.set(None);
                let mut su = g_subject;
                su.set(String::new());
                let mut ro = g_role;
                ro.set(String::new());
                let mut sc = g_scope;
                sc.set("holding".to_owned());
                let mut nd = g_node;
                nd.set(String::new());
                let mut un = g_until;
                un.set(String::new());
                let mut rs = g_reason;
                rs.set(String::new());
                let mut snap = snapshot_r;
                snap.restart();
            }
            Err(error) => {
                let revoked = grant_revoked(&error);
                let mut f = g_apply_failed;
                f.set(Some(error));
                if revoked {
                    let mut snap = snapshot_r;
                    snap.restart();
                }
            }
        }
    });
    let i_subject = use_signal(String::new);
    let i_role = use_signal(String::new);
    let i_scope = use_signal(|| "holding".to_owned());
    let i_node = use_signal(String::new);
    let i_until = use_signal(String::new);
    let i_reason = use_signal(String::new);
    let i_change = use_signal(|| None::<Value>);
    let i_marker = use_signal(|| None::<String>);
    let i_stage = use_signal(|| None::<AccessPreview>);
    let i_preview_failed = use_signal(|| None::<ItError>);
    let i_held = use_signal(|| None::<HeldApply>);
    let i_attempt = use_signal(|| None::<HeldApply>);
    let i_apply_failed = use_signal(|| None::<ItError>);
    let i_notice = use_signal(|| None::<String>);
    let i_key_error = use_signal(|| None::<String>);
    let i_preview_port = port.clone();
    let i_preview_r = use_resource(move || {
        let p = i_preview_port.clone();
        async move {
            let marker = i_marker.read().clone();
            match marker {
                Some(marker) => match i_change.read().clone() {
                    Some(change) => Some((marker, p.preview_access_change(&change).await)),
                    None => None,
                },
                None => None,
            }
        }
    });
    let i_apply_port = port.clone();
    let i_apply_r = use_resource(move || {
        let p = i_apply_port.clone();
        async move {
            let held_now = i_attempt.read().clone();
            match held_now {
                Some(held_now) => Some((
                    held_now.key.clone(),
                    p.apply_access_change(&held_now.token, &held_now.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(marker) = i_marker.read().clone() else {
            return;
        };
        let outcome = (*i_preview_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != marker {
            return;
        }
        let mut m = i_marker;
        m.set(None);
        match result {
            Ok(preview) => {
                let mut s = i_stage;
                s.set(Some(preview));
            }
            Err(error) => {
                let revoked = grant_revoked(&error);
                let mut f = i_preview_failed;
                f.set(Some(error));
                if revoked {
                    let mut snap = snapshot_r;
                    snap.restart();
                }
            }
        }
    });
    use_effect(move || {
        let spent = i_attempt.read().clone();
        let Some(spent) = spent else {
            return;
        };
        let outcome = (*i_apply_r.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != spent.key {
            return;
        }
        let mut a = i_attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let text = match &receipt.invitation_id {
                    Some(invitation_id) => {
                        format!(
                            "Invitation sent. Invitation {invitation_id} is ready for the person to accept."
                        )
                    }
                    None => "Invitation sent.".to_owned(),
                };
                let mut n = i_notice;
                n.set(Some(text));
                let mut s = i_stage;
                s.set(None);
                let mut c = i_change;
                c.set(None);
                let mut h = i_held;
                h.set(None);
                let mut su = i_subject;
                su.set(String::new());
                let mut ro = i_role;
                ro.set(String::new());
                let mut sc = i_scope;
                sc.set("holding".to_owned());
                let mut nd = i_node;
                nd.set(String::new());
                let mut un = i_until;
                un.set(String::new());
                let mut rs = i_reason;
                rs.set(String::new());
                let mut snap = snapshot_r;
                snap.restart();
            }
            Err(error) => {
                let revoked = grant_revoked(&error);
                let mut f = i_apply_failed;
                f.set(Some(error));
                if revoked {
                    let mut snap = snapshot_r;
                    snap.restart();
                }
            }
        }
    });
    let e_role = use_signal(String::new);
    let e_name = use_signal(String::new);
    let e_perms = use_signal(Vec::<String>::new);
    let e_scopes = use_signal(|| vec!["holding".to_owned()]);
    let e_reason = use_signal(String::new);
    let e_change = use_signal(|| None::<Value>);
    let e_marker = use_signal(|| None::<String>);
    let e_stage = use_signal(|| None::<AccessPreview>);
    let e_preview_failed = use_signal(|| None::<ItError>);
    let e_held = use_signal(|| None::<HeldApply>);
    let e_attempt = use_signal(|| None::<HeldApply>);
    let e_apply_failed = use_signal(|| None::<ItError>);
    let e_notice = use_signal(|| None::<String>);
    let e_key_error = use_signal(|| None::<String>);
    let e_preview_port = port.clone();
    let e_preview_r = use_resource(move || {
        let p = e_preview_port.clone();
        async move {
            let marker = e_marker.read().clone();
            match marker {
                Some(marker) => match e_change.read().clone() {
                    Some(change) => Some((marker, p.preview_access_change(&change).await)),
                    None => None,
                },
                None => None,
            }
        }
    });
    let e_apply_port = port.clone();
    let e_apply_r = use_resource(move || {
        let p = e_apply_port.clone();
        async move {
            let held_now = e_attempt.read().clone();
            match held_now {
                Some(held_now) => Some((
                    held_now.key.clone(),
                    p.apply_access_change(&held_now.token, &held_now.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(marker) = e_marker.read().clone() else {
            return;
        };
        let outcome = (*e_preview_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != marker {
            return;
        }
        let mut m = e_marker;
        m.set(None);
        match result {
            Ok(preview) => {
                let mut st = e_stage;
                st.set(Some(preview));
            }
            Err(error) => {
                let revoked = grant_revoked(&error);
                let mut f = e_preview_failed;
                f.set(Some(error));
                if revoked {
                    let mut snap = snapshot_r;
                    snap.restart();
                }
            }
        }
    });
    use_effect(move || {
        let spent = e_attempt.read().clone();
        let Some(spent) = spent else {
            return;
        };
        let outcome = (*e_apply_r.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != spent.key {
            return;
        }
        let mut a = e_attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let mut n = e_notice;
                n.set(Some(format!(
                    "Role updated ({}). The snapshot is reloading.",
                    receipt.id
                )));
                let mut st = e_stage;
                st.set(None);
                let mut c = e_change;
                c.set(None);
                let mut h = e_held;
                h.set(None);
                let mut ro = e_role;
                ro.set(String::new());
                let mut nm = e_name;
                nm.set(String::new());
                let mut ps = e_perms;
                ps.set(Vec::new());
                let mut sc = e_scopes;
                sc.set(vec!["holding".to_owned()]);
                let mut rs = e_reason;
                rs.set(String::new());
                let mut snap = snapshot_r;
                snap.restart();
            }
            Err(error) => {
                let revoked = grant_revoked(&error);
                let mut f = e_apply_failed;
                f.set(Some(error));
                if revoked {
                    let mut snap = snapshot_r;
                    snap.restart();
                }
            }
        }
    });
    let a_name = use_signal(String::new);
    let a_email = use_signal(String::new);
    let a_reason = use_signal(String::new);
    let a_change = use_signal(|| None::<Value>);
    let a_marker = use_signal(|| None::<String>);
    let a_stage = use_signal(|| None::<AccessPreview>);
    let a_preview_failed = use_signal(|| None::<ItError>);
    let a_held = use_signal(|| None::<HeldApply>);
    let a_attempt = use_signal(|| None::<HeldApply>);
    let a_apply_failed = use_signal(|| None::<ItError>);
    let a_notice = use_signal(|| None::<String>);
    let a_key_error = use_signal(|| None::<String>);
    let a_preview_port = port.clone();
    let a_preview_r = use_resource(move || {
        let p = a_preview_port.clone();
        async move {
            let marker = a_marker.read().clone();
            match marker {
                Some(marker) => match a_change.read().clone() {
                    Some(change) => Some((marker, p.preview_access_change(&change).await)),
                    None => None,
                },
                None => None,
            }
        }
    });
    let a_apply_port = port.clone();
    let a_apply_r = use_resource(move || {
        let p = a_apply_port.clone();
        async move {
            let held_now = a_attempt.read().clone();
            match held_now {
                Some(held_now) => Some((
                    held_now.key.clone(),
                    p.apply_access_change(&held_now.token, &held_now.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(marker) = a_marker.read().clone() else {
            return;
        };
        let outcome = (*a_preview_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != marker {
            return;
        }
        let mut m = a_marker;
        m.set(None);
        match result {
            Ok(preview) => {
                let mut s = a_stage;
                s.set(Some(preview));
            }
            Err(error) => {
                let revoked = grant_revoked(&error);
                let mut f = a_preview_failed;
                f.set(Some(error));
                if revoked {
                    let mut snap = snapshot_r;
                    snap.restart();
                }
            }
        }
    });
    use_effect(move || {
        let spent = a_attempt.read().clone();
        let Some(spent) = spent else {
            return;
        };
        let outcome = (*a_apply_r.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != spent.key {
            return;
        }
        let mut a = a_attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let mut n = a_notice;
                n.set(Some(format!(
                    "Person created ({}). It is ready for an access request or invitation.",
                    receipt.id
                )));
                let mut s = a_stage;
                s.set(None);
                let mut c = a_change;
                c.set(None);
                let mut h = a_held;
                h.set(None);
                let mut nm = a_name;
                nm.set(String::new());
                let mut em = a_email;
                em.set(String::new());
                let mut rs = a_reason;
                rs.set(String::new());
                let mut snap = snapshot_r;
                snap.restart();
            }
            Err(error) => {
                let revoked = grant_revoked(&error);
                let mut f = a_apply_failed;
                f.set(Some(error));
                if revoked {
                    let mut snap = snapshot_r;
                    snap.restart();
                }
            }
        }
    });
    let reload_setup = Callback::new(move |_: ()| {
        let mut r = snapshot_r;
        r.restart();
    });
    let got = snapshot_r.read();
    let retry_snapshot = Callback::new(move |_: ()| {
        let mut r = snapshot_r;
        r.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            { head("Access setup", &holding_slug) }
            match view((*got).as_ref()) {
                View::Wait => rsx! {
                    section { class: "it-card", aria_label: "Access setup",
                        p { class: "it-muted", role: "status", "Loading…" }
                    }
                },
                View::Fail(error) => rsx! {
                    section { class: "it-card", aria_label: "Access setup",
                        { fail_block(error, retry_snapshot) }
                    }
                },
                View::Ready(snapshot) => {
                    if snapshot.can_apply {
                        rsx! {
                            div {
                                section { class: "it-card", aria_label: "Role settings",
                                    h2 { class: "it-h2", "Role settings" }
                                    p { class: "it-muted", "Create a role from permissions you can grant. The role is reviewed before it is created." }
                                    { role_setup_panel(snapshot, r_name, r_perms, r_scopes, r_reason, None, r_change, r_marker, r_stage, r_preview_failed, r_held, r_attempt, r_apply_failed, r_notice, r_key_error, reload_setup.clone()) }
                                }
                                section { class: "it-card", aria_label: "Edit custom role",
                                    h2 { class: "it-h2", "Edit custom role" }
                                    p { class: "it-muted", "Change the name, permissions, or scopes of a custom role from the access snapshot. Built-in roles cannot be edited. The change is reviewed before it is applied." }
                                    { role_setup_panel(snapshot, e_name, e_perms, e_scopes, e_reason, Some(e_role), e_change, e_marker, e_stage, e_preview_failed, e_held, e_attempt, e_apply_failed, e_notice, e_key_error, reload_setup.clone()) }
                                }
                                section { class: "it-card", aria_label: "Access request",
                                    h2 { class: "it-h2", "Access request" }
                                    p { class: "it-muted", "Request access for a person with a delegable role. The request is reviewed before it is granted." }
                                    { grant_setup_panel(snapshot, false, g_subject, g_role, g_scope, g_node, g_until, g_reason, g_change, g_marker, g_stage, g_preview_failed, g_held, g_attempt, g_apply_failed, g_notice, g_key_error, reload_setup.clone()) }
                                }
                                section { class: "it-card", aria_label: "Create person",
                                    h2 { class: "it-h2", "Create person" }
                                    p { class: "it-muted", "Add a person with a name and email address. The person is reviewed before it is created, and can then be used in an access request or invitation." }
                                    { person_setup_panel(snapshot, a_name, a_email, a_reason, a_change, a_marker, a_stage, a_preview_failed, a_held, a_attempt, a_apply_failed, a_notice, a_key_error, reload_setup.clone()) }
                                }
                                section { class: "it-card", aria_label: "Invite person",
                                    h2 { class: "it-h2", "Invite person" }
                                    p { class: "it-muted", "Invite a person who has no account yet to an email address on file with a delegable role. The invitation is reviewed before it is sent." }
                                    { grant_setup_panel(snapshot, true, i_subject, i_role, i_scope, i_node, i_until, i_reason, i_change, i_marker, i_stage, i_preview_failed, i_held, i_attempt, i_apply_failed, i_notice, i_key_error, reload_setup.clone()) }
                                }
                            }
                        }
                    } else {
                        rsx! {
                            section { class: "it-card", aria_label: "Access setup",
                                div { class: "it-empty",
                                    p { class: "it-empty-title", "Access setup is not open to your access" }
                                    p { class: "it-muted", "Preparing roles or access requests needs iam.access.apply. Ask a holding administrator if this access is required." }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ItSuite(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let key = scope_key(&port, &holding_slug);
    rsx! {
        div { key: "{key}",
            SuiteBody { port: PortHandle(port), holding_slug: holding_slug }
        }
    }
}

#[allow(non_snake_case)]
#[component]
fn SuiteBody(port: PortHandle, holding_slug: String) -> Element {
    let port = port.0;
    let ent_port = port.clone();
    let ent_probe = use_resource(move || {
        let p = ent_port.clone();
        async move { p.list_entries(None).await }
    });
    let asg_port = port.clone();
    let asg_probe = use_resource(move || {
        let p = asg_port.clone();
        async move { p.list_assignments().await }
    });
    let agt_port = port.clone();
    let agt_probe = use_resource(move || {
        let p = agt_port.clone();
        async move { p.list_agents().await }
    });
    let snap_port = port.clone();
    let snap_probe = use_resource(move || {
        let p = snap_port.clone();
        async move { p.get_access_snapshot().await }
    });
    let apv_port = port.clone();
    let apv_probe = use_resource(move || {
        let p = apv_port.clone();
        async move { p.list_approvals().await }
    });
    let ai_port = port.clone();
    let ai_probe = use_resource(move || {
        let p = ai_port.clone();
        async move { p.ai_overview().await }
    });
    let ntf_port = port.clone();
    let ntf_probe = use_resource(move || {
        let p = ntf_port.clone();
        async move { p.get_notification_settings().await }
    });
    let exc_port = port.clone();
    let exc_probe = use_resource(move || {
        let p = exc_port.clone();
        async move { p.list_executive_reports().await }
    });
    let dir_port = port.clone();
    let dir_probe = use_resource(move || {
        let p = dir_port.clone();
        async move { p.list_directory().await }
    });
    let gpo_port = port.clone();
    let gpo_probe = use_resource(move || {
        let p = gpo_port.clone();
        async move { p.list_gpo_overview().await }
    });
    let res_port = port.clone();
    let res_probe = use_resource(move || {
        let p = res_port.clone();
        async move { p.list_resources().await }
    });
    let set_port = port.clone();
    let set_probe = use_resource(move || {
        let p = set_port.clone();
        async move { p.list_settings().await }
    });
    let rdy_port = port.clone();
    let rdy_probe = use_resource(move || {
        let p = rdy_port.clone();
        async move { p.get_readiness().await }
    });
    let usg_port = port.clone();
    let usg_probe = use_resource(move || {
        let p = usg_port.clone();
        async move {
            let m = bangkok_month().await;
            if m.is_empty() {
                (m, Err(ItError::Invalid("month is required".to_owned())))
            } else {
                let outcome = p.get_usage(&m).await;
                (m, outcome)
            }
        }
    });
    let mut section = use_signal(|| Section::Home);
    use_effect(move || {
        let got_ent = ent_probe.read();
        let got_asg = asg_probe.read();
        let got_agt = agt_probe.read();
        let got_snap = snap_probe.read();
        let got_apv = apv_probe.read();
        let got_ai = ai_probe.read();
        let got_ntf = ntf_probe.read();
        let got_exc = exc_probe.read();
        let got_dir = dir_probe.read();
        let got_gpo = gpo_probe.read();
        let got_res = res_probe.read();
        let got_set = set_probe.read();
        let got_rdy = rdy_probe.read();
        let got_usg = usg_probe.read();
        let (usage_month, usage_outcome): (String, Option<Result<UsageReport, ItError>>) =
            match &*got_usg {
                Some((month, outcome)) => (month.clone(), Some(outcome.clone())),
                None => (String::new(), None),
            };
        let list = suite_open(Probes {
            entries: (*got_ent).as_ref(),
            assignments: (*got_asg).as_ref(),
            agents: (*got_agt).as_ref(),
            snapshot: (*got_snap).as_ref(),
            approvals: (*got_apv).as_ref(),
            ai: (*got_ai).as_ref(),
            notif: (*got_ntf).as_ref(),
            exec: (*got_exc).as_ref(),
            directory: (*got_dir).as_ref(),
            policies: (*got_gpo).as_ref(),
            resources: (*got_res).as_ref(),
            settings: (*got_set).as_ref(),
            ready: (*got_rdy).as_ref(),
            usage_month: &usage_month,
            usage: usage_outcome.as_ref(),
        });
        let cur = *section.read();
        if let Some(restored) = restore_section(&list, cur) {
            if restored != cur {
                let mut next = section;
                next.set(restored);
            }
        }
    });
    let got_ent = ent_probe.read();
    let got_asg = asg_probe.read();
    let got_agt = agt_probe.read();
    let got_snap = snap_probe.read();
    let got_apv = apv_probe.read();
    let got_ai = ai_probe.read();
    let got_ntf = ntf_probe.read();
    let got_exc = exc_probe.read();
    let got_dir = dir_probe.read();
    let got_gpo = gpo_probe.read();
    let got_res = res_probe.read();
    let got_set = set_probe.read();
    let got_rdy = rdy_probe.read();
    let got_usg = usg_probe.read();
    let (usage_month, usage_outcome): (String, Option<Result<UsageReport, ItError>>) =
        match &*got_usg {
            Some((month, outcome)) => (month.clone(), Some(outcome.clone())),
            None => (String::new(), None),
        };
    let probes_now = Probes {
        entries: (*got_ent).as_ref(),
        assignments: (*got_asg).as_ref(),
        agents: (*got_agt).as_ref(),
        snapshot: (*got_snap).as_ref(),
        approvals: (*got_apv).as_ref(),
        ai: (*got_ai).as_ref(),
        notif: (*got_ntf).as_ref(),
        exec: (*got_exc).as_ref(),
        directory: (*got_dir).as_ref(),
        policies: (*got_gpo).as_ref(),
        resources: (*got_res).as_ref(),
        settings: (*got_set).as_ref(),
        ready: (*got_rdy).as_ref(),
        usage_month: &usage_month,
        usage: usage_outcome.as_ref(),
    };
    let open = suite_open(probes_now);
    let settled = (*got_ent).is_some()
        && (*got_asg).is_some()
        && (*got_agt).is_some()
        && (*got_snap).is_some()
        && (*got_apv).is_some()
        && (*got_ai).is_some()
        && (*got_ntf).is_some()
        && (*got_exc).is_some()
        && (*got_dir).is_some()
        && (*got_gpo).is_some()
        && (*got_res).is_some()
        && (*got_set).is_some()
        && (*got_rdy).is_some()
        && (*got_usg).is_some();
    let cur = *section.read();
    let cur_grant = suite_grant(cur, probes_now);
    let cur_error = match cur {
        Section::Home => match (&*got_ent, &*got_asg) {
            (Some(Err(error)), _) => error_line(error),
            (_, Some(Err(error))) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::Entries => match &*got_ent {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::Assignments => match &*got_asg {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::Agents => match &*got_agt {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::AccessSetup => match &*got_snap {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::Approvals => match &*got_apv {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::AiProviders => match &*got_ai {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::Notifications => match &*got_ntf {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::ExecutiveReports => match &*got_exc {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::Directory => match &*got_dir {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::Policies => match &*got_gpo {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::Resources => match &*got_res {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::Settings => match &*got_set {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::Readiness => match &*got_rdy {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
        Section::Usage => match &usage_outcome {
            Some(Err(error)) => error_line(error),
            _ => "Something went wrong. Try again.".to_owned(),
        },
    };
    let ent_unknown = section_retry(section_grant(
        Section::Entries,
        (*got_ent).as_ref(),
        None,
        None,
        None,
    ));
    let asg_unknown = section_retry(section_grant(
        Section::Assignments,
        None,
        (*got_asg).as_ref(),
        None,
        None,
    ));
    let agt_unknown = section_retry(section_grant(
        Section::Agents,
        None,
        None,
        (*got_agt).as_ref(),
        None,
    ));
    let snap_unknown = section_retry(section_grant(
        Section::AccessSetup,
        None,
        None,
        None,
        (*got_snap).as_ref(),
    ));
    let apv_unknown = section_retry(approval_grant((*got_apv).as_ref()));
    let ai_unknown = section_retry(ai_grant((*got_ai).as_ref()));
    let ntf_unknown = section_retry(notification_grant((*got_ntf).as_ref()));
    let exc_unknown = section_retry(executive_grant((*got_exc).as_ref()));
    let dir_unknown = section_retry(directory_grant((*got_dir).as_ref()));
    let gpo_unknown = section_retry(policies_grant((*got_gpo).as_ref()));
    let res_unknown = section_retry(resources_grant((*got_res).as_ref()));
    let set_unknown = section_retry(settings_grant((*got_set).as_ref()));
    let rdy_unknown = section_retry(readiness_grant((*got_rdy).as_ref()));
    let usg_unknown = section_retry(suite_grant(Section::Usage, probes_now));
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            nav { class: "it-nav", role: "tablist", aria_label: "Technology sections",
                for sec in open.clone() {
                    button {
                        key: "{tab_id(sec)}",
                        id: "{tab_id(sec)}",
                        class: if sec == cur { "it-tab it-tab-active" } else { "it-tab" },
                        role: "tab",
                        aria_selected: if sec == cur { "true" } else { "false" },
                        tabindex: if sec == cur { "0" } else { "-1" },
                        onclick: move |_| section.set(sec),
                        onkeydown: move |evt| {
                            let got_ent = ent_probe.read();
                            let got_asg = asg_probe.read();
                            let got_agt = agt_probe.read();
                            let got_snap = snap_probe.read();
                            let got_apv = apv_probe.read();
                            let got_ai = ai_probe.read();
                            let got_ntf = ntf_probe.read();
                            let got_exc = exc_probe.read();
                            let got_dir = dir_probe.read();
                            let got_gpo = gpo_probe.read();
                            let got_res = res_probe.read();
                            let got_set = set_probe.read();
                            let got_rdy = rdy_probe.read();
                            let got_usg = usg_probe.read();
                            let (usage_month, usage_outcome): (
                                String,
                                Option<Result<UsageReport, ItError>>,
                            ) = match &*got_usg {
                                Some((month, outcome)) => {
                                    (month.clone(), Some(outcome.clone()))
                                }
                                None => (String::new(), None),
                            };
                            let list = suite_open(Probes {
                                entries: (*got_ent).as_ref(),
                                assignments: (*got_asg).as_ref(),
                                agents: (*got_agt).as_ref(),
                                snapshot: (*got_snap).as_ref(),
                                approvals: (*got_apv).as_ref(),
                                ai: (*got_ai).as_ref(),
                                notif: (*got_ntf).as_ref(),
                                exec: (*got_exc).as_ref(),
                                directory: (*got_dir).as_ref(),
                                policies: (*got_gpo).as_ref(),
                                resources: (*got_res).as_ref(),
                                settings: (*got_set).as_ref(),
                                ready: (*got_rdy).as_ref(),
                                usage_month: &usage_month,
                                usage: usage_outcome.as_ref(),
                            });
                            let next = match evt.key() {
                                Key::Named(NamedKey::ArrowRight) => step_in(&list, sec, true),
                                Key::Named(NamedKey::ArrowLeft) => step_in(&list, sec, false),
                                Key::Named(NamedKey::Home) => list.first().copied(),
                                Key::Named(NamedKey::End) => list.last().copied(),
                                _ => None,
                            };
                            if let Some(next) = next {
                                evt.prevent_default();
                                section.set(next);
                                focus_id(&tab_id(next));
                            }
                        },
                        "{sec.label()}"
                    }
                }
            }
            if !settled && open.is_empty() {
                p { class: "it-muted", role: "status", "Checking which sections your access opens\u{2026}" }
            }
            if settled && open.is_empty() {
                section { class: "it-card", aria_label: "Technology sections",
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No Technology sections are open to your access" }
                        p { class: "it-muted", "Your access does not open any Technology sections. Ask a holding administrator if access to Technology administration is required." }
                    }
                }
            }
            if open.contains(&cur) && section_open(cur_grant) {
                div {
                    role: "tabpanel",
                    aria_labelledby: "{tab_id(cur)}",
                    class: "it-panel",
                    match cur {
                        Section::Home => rsx! { { it_home(port.clone(), holding_slug.clone()) } },
                        Section::Entries => rsx! { { EntryList(port.clone(), holding_slug.clone()) } },
                        Section::Assignments => rsx! { { AssignmentList(port.clone(), holding_slug.clone()) } },
                        Section::Agents => rsx! { { AgentList(port.clone(), holding_slug.clone()) } },
                        Section::AccessSetup => rsx! { { AccessSetup(port.clone(), holding_slug.clone()) } },
                        Section::Approvals => rsx! { { ApprovalSection(port.clone(), holding_slug.clone()) } },
                        Section::AiProviders => rsx! { { AiAdminSection(port.clone(), holding_slug.clone()) } },
                        Section::Notifications => rsx! { { NotificationsSection(port.clone(), holding_slug.clone()) } },
                        Section::ExecutiveReports => rsx! { { ExecutiveSection(port.clone(), holding_slug.clone()) } },
                        Section::Directory => rsx! { { DirectorySection(port.clone(), holding_slug.clone()) } },
                        Section::Policies => rsx! { { PoliciesSection(port.clone(), holding_slug.clone()) } },
                        Section::Resources => rsx! { { ResourcesSection(port.clone(), holding_slug.clone()) } },
                        Section::Settings => rsx! { { SettingsSection(port.clone(), holding_slug.clone()) } },
                        Section::Readiness => rsx! { { ReadinessSection(port.clone(), holding_slug.clone()) } },
                        Section::Usage => rsx! { { UsageSection(port.clone(), holding_slug.clone(), usage_month.clone()) } },
                    }
                }
            }
            if open.contains(&cur) && section_retry(cur_grant) {
                section { class: "it-card", aria_label: "{cur.label()}", role: "alert",
                    p { class: "it-error", "{cur_error}" }
                    button {
                        class: "it-btn it-btn-ghost",
                        onclick: move |_| {
                            if ent_unknown {
                                let mut ent = ent_probe;
                                ent.restart();
                            }
                            if asg_unknown {
                                let mut asg = asg_probe;
                                asg.restart();
                            }
                            if agt_unknown {
                                let mut agt = agt_probe;
                                agt.restart();
                            }
                            if snap_unknown {
                                let mut snap = snap_probe;
                                snap.restart();
                            }
                            if apv_unknown {
                                let mut apv = apv_probe;
                                apv.restart();
                            }
                            if ai_unknown {
                                let mut ai = ai_probe;
                                ai.restart();
                            }
                            if ntf_unknown {
                                let mut ntf = ntf_probe;
                                ntf.restart();
                            }
                            if exc_unknown {
                                let mut exc = exc_probe;
                                exc.restart();
                            }
                            if dir_unknown {
                                let mut dir = dir_probe;
                                dir.restart();
                            }
                            if gpo_unknown {
                                let mut gpo = gpo_probe;
                                gpo.restart();
                            }
                            if res_unknown {
                                let mut res = res_probe;
                                res.restart();
                            }
                            if set_unknown {
                                let mut set = set_probe;
                                set.restart();
                            }
                            if rdy_unknown {
                                let mut rdy = rdy_probe;
                                rdy.restart();
                            }
                            if usg_unknown {
                                let mut usg = usg_probe;
                                usg.restart();
                            }
                        },
                        "Try again"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod suite_tests {
    use super::*;

    fn sample_entry(id: &str, label: &str, email: &str) -> Entry {
        Entry {
            id: id.to_owned(),
            kind: "person".to_owned(),
            label: label.to_owned(),
            email: email.to_owned(),
            user_id: "u-1".to_owned(),
            person_id: "p-1".to_owned(),
            connection_id: String::new(),
            external_id: String::new(),
            source: "ERPX".to_owned(),
            status: "active".to_owned(),
            account: "ERPX account".to_owned(),
            sync: "Local record".to_owned(),
            access_status: "granted".to_owned(),
        }
    }

    struct StampPort(&'static str);

    impl ItPort for StampPort {
        fn list_entries<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
            Box::pin(async {
                Ok(EntryPage {
                    items: Vec::new(),
                    total: 0,
                    next_cursor: None,
                })
            })
        }

        fn get_entry<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<EntryDetail>> {
            Box::pin(async { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
            Box::pin(async {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Assignment>> {
            Box::pin(async { Ok(None) })
        }

        fn directory_scope_stamp(&self) -> String {
            self.0.to_owned()
        }
    }

    #[test]
    fn scope_key_changes_with_slug_stamp_and_port_instance() {
        let first: Arc<dyn ItPort> = Arc::new(StampPort("co-1"));
        let same_stamp: Arc<dyn ItPort> = Arc::new(StampPort("co-1"));
        let other_company: Arc<dyn ItPort> = Arc::new(StampPort("co-2"));
        let base = scope_key(&first, "acme");
        assert_eq!(scope_key(&first, "acme"), base);
        assert_ne!(scope_key(&first, "northstar"), base);
        assert_ne!(scope_key(&other_company, "acme"), base);
        assert_ne!(scope_key(&same_stamp, "acme"), base);
    }

    #[test]
    fn scoped_rejects_stale_data_and_error() {
        let prior = "prior".to_owned();
        let current = "current".to_owned();
        assert!(matches!(scoped(&prior, &current, Ok(1)), None));
        assert!(matches!(
            scoped::<i32, String>(&prior, &current, Err(ItError::NotFound)),
            None
        ));
        assert!(matches!(scoped(&current, &current, Ok(1)), Some(Ok(1))));
        assert!(matches!(
            scoped::<i32, String>(&current, &current, Err(ItError::NotFound)),
            Some(Err(ItError::NotFound))
        ));
        let came = (AgentKind::Version, "same".to_owned());
        let want = (AgentKind::Pool, "same".to_owned());
        assert!(matches!(scoped(&came, &want, Ok(1)), None));
    }

    #[test]
    fn scoped_record_distinguishes_pending_unselected_and_stale() {
        let prior = "prior".to_owned();
        let current = "current".to_owned();
        let want = Some(current.clone());
        assert!(matches!(scoped_record::<i32, String>(&None, &want), None));
        assert!(matches!(
            scoped_record::<i32, String>(&Some(None), &want),
            None
        ));
        assert!(matches!(
            scoped_record(&Some(Some((current.clone(), Ok(Some(1))))), &want),
            Some(Ok(Some(1)))
        ));
        assert!(matches!(
            scoped_record::<i32, String>(&Some(Some((current.clone(), Ok(None)))), &want),
            Some(Ok(None))
        ));
        assert!(matches!(
            scoped_record::<i32, String>(
                &Some(Some((current.clone(), Err(ItError::NotFound)))),
                &want
            ),
            Some(Err(ItError::NotFound))
        ));
        assert!(matches!(
            scoped_record(&Some(Some((prior.clone(), Ok(Some(1))))), &want),
            None
        ));
        assert!(matches!(
            scoped_record::<i32, String>(
                &Some(Some((prior.clone(), Err(ItError::NotFound)))),
                &want
            ),
            None
        ));
        assert!(matches!(
            scoped_record(&Some(Some((current.clone(), Ok(Some(1))))), &None),
            None
        ));
        let came = (AgentKind::Version, "same".to_owned());
        let kind_want = Some((AgentKind::Pool, "same".to_owned()));
        assert!(matches!(
            scoped_record(&Some(Some((came, Ok(Some(1))))), &kind_want),
            None
        ));
        let came = (AgentKind::Pool, "same".to_owned());
        assert!(matches!(
            scoped_record(&Some(Some((came, Ok(Some(1))))), &kind_want),
            Some(Ok(Some(1)))
        ));
    }

    #[test]
    fn section_step_wraps_both_ways() {
        assert_eq!(section_step(Section::Home, true), Section::Entries);
        assert_eq!(section_step(Section::Entries, true), Section::Assignments);
        assert_eq!(section_step(Section::Assignments, true), Section::Directory);
        assert_eq!(section_step(Section::Directory, true), Section::Policies);
        assert_eq!(section_step(Section::Policies, true), Section::Resources);
        assert_eq!(section_step(Section::Resources, true), Section::Settings);
        assert_eq!(section_step(Section::Settings, true), Section::Agents);
        assert_eq!(section_step(Section::Agents, true), Section::AccessSetup);
        assert_eq!(section_step(Section::AccessSetup, true), Section::Approvals);
        assert_eq!(section_step(Section::Approvals, true), Section::AiProviders);
        assert_eq!(
            section_step(Section::AiProviders, true),
            Section::Notifications
        );
        assert_eq!(
            section_step(Section::Notifications, true),
            Section::ExecutiveReports
        );
        assert_eq!(
            section_step(Section::ExecutiveReports, true),
            Section::Readiness
        );
        assert_eq!(section_step(Section::Readiness, true), Section::Usage);
        assert_eq!(section_step(Section::Usage, true), Section::Home);
        assert_eq!(section_step(Section::Home, false), Section::Usage);
        assert_eq!(section_step(Section::Usage, false), Section::Readiness);
        assert_eq!(section_step(Section::AccessSetup, false), Section::Agents);
        assert_eq!(section_step(Section::Agents, false), Section::Settings);
        assert_eq!(section_step(Section::Settings, false), Section::Resources);
        assert_eq!(section_step(Section::Resources, false), Section::Policies);
        assert_eq!(section_step(Section::Policies, false), Section::Directory);
        assert_eq!(section_step(Section::Directory, false), Section::Assignments);
        assert_eq!(section_step(Section::Entries, false), Section::Home);
    }

    #[test]
    fn tab_ids_are_stable_and_unique() {
        assert_eq!(Section::all().len(), 15);
        let ids: Vec<String> = Section::all().iter().map(|sec| tab_id(*sec)).collect();
        assert_eq!(
            ids,
            vec![
                "it-tab-home",
                "it-tab-entries",
                "it-tab-assignments",
                "it-tab-directory",
                "it-tab-policies",
                "it-tab-resources",
                "it-tab-settings",
                "it-tab-agents",
                "it-tab-access-setup",
                "it-tab-approvals",
                "it-tab-ai-providers",
                "it-tab-notifications",
                "it-tab-executive-reports",
                "it-tab-readiness",
                "it-tab-usage"
            ]
        );
    }

    #[test]
    fn entry_filter_matches_loaded_fields_case_insensitively() {
        let page = EntryPage {
            items: vec![
                sample_entry("person:p-1", "Ada", "ada@example.test"),
                sample_entry("group:c-1:g-1", "Ops", ""),
            ],
            total: 2,
            next_cursor: None,
        };
        assert_eq!(visible_entries(&page, "").len(), 2);
        let by_label = visible_entries(&page, "ADA");
        assert_eq!(by_label.len(), 1);
        assert_eq!(by_label[0].label, "Ada");
        assert_eq!(visible_entries(&page, "example.test").len(), 1);
        assert_eq!(visible_entries(&page, "missing").len(), 0);
        assert!(entry_matches(&page.items[1], "group"));
    }

    fn sample_assignment(active: bool, version: i64) -> Assignment {
        Assignment {
            id: "as-1".to_owned(),
            user_id: "u-1".to_owned(),
            role: "role-admin".to_owned(),
            scope_kind: "company".to_owned(),
            source: "manual".to_owned(),
            version,
            active,
            company_id: "co-1".to_owned(),
            branch_id: None,
            scope_node_id: None,
            valid_from: 10,
            valid_until: 20,
            revoked_at: None,
            person_id: Some("p-1".to_owned()),
            connection_id: None,
            identity_status: Some("active".to_owned()),
            login_policy: Some("local".to_owned()),
            group_name: None,
            connection_status: None,
            directory_enabled: None,
        }
    }

    #[test]
    fn toggle_in_adds_and_removes() {
        let mut list: Vec<String> = Vec::new();
        toggle_in(&mut list, "holding");
        assert_eq!(list, vec!["holding".to_owned()]);
        toggle_in(&mut list, "branch");
        assert_eq!(list, vec!["holding".to_owned(), "branch".to_owned()]);
        toggle_in(&mut list, "holding");
        assert_eq!(list, vec!["branch".to_owned()]);
    }

    #[test]
    fn can_revoke_only_for_active_in_range_assignments() {
        assert!(can_revoke(&sample_assignment(true, 3)));
        assert!(can_revoke(&sample_assignment(true, 1)));
        assert!(!can_revoke(&sample_assignment(false, 3)));
        assert!(!can_revoke(&sample_assignment(true, 0)));
        assert!(!can_revoke(&sample_assignment(true, 1_000_000_001)));
        let mut revoked = sample_assignment(true, 3);
        revoked.revoked_at = Some(99);
        assert!(!can_revoke(&revoked));
        let mut inactive_revoked = sample_assignment(false, 3);
        inactive_revoked.revoked_at = Some(99);
        assert!(!can_revoke(&inactive_revoked));
    }

    fn sample_agent_assign(status: &str, version: i64) -> AgentAssign {
        AgentAssign {
            id: "aga-1".to_owned(),
            agent_version_id: "av-1".to_owned(),
            version_number: 2,
            agent_name: "Support agent".to_owned(),
            pool_id: "pool-1".to_owned(),
            user_id: "u-1".to_owned(),
            scope_path: "/work".to_owned(),
            status: status.to_owned(),
            effective_status: status.to_owned(),
            version,
            created_at: 100,
            updated_at: 200,
        }
    }

    #[test]
    fn can_revoke_agent_only_for_active_in_range_assignments() {
        assert!(can_revoke_agent(&sample_agent_assign("active", 3)));
        assert!(can_revoke_agent(&sample_agent_assign("active", 1)));
        assert!(!can_revoke_agent(&sample_agent_assign("revoked", 3)));
        assert!(!can_revoke_agent(&sample_agent_assign("draft", 3)));
        assert!(!can_revoke_agent(&sample_agent_assign("active", 0)));
        assert!(!can_revoke_agent(&sample_agent_assign("active", 1_000_000_001)));
        let mut blank = sample_agent_assign("active", 3);
        blank.id = String::new();
        assert!(!can_revoke_agent(&blank));
        let mut spaced = sample_agent_assign("active", 3);
        spaced.id = "bad id".to_owned();
        assert!(can_revoke_agent(&spaced));
        let mut long = sample_agent_assign("active", 3);
        long.id = "x".repeat(201);
        assert!(!can_revoke_agent(&long));
    }

    #[test]
    fn write_failures_lock_and_conflicts_are_not_retryable() {
        assert!(write_uncertain(&ItError::Uncertain("lost".to_owned())));
        assert!(write_uncertain(&ItError::Unavailable("down".to_owned())));
        assert!(!write_uncertain(&ItError::Conflict("stale".to_owned())));
        assert!(write_locked(&ItError::Conflict("stale".to_owned())));
        assert!(write_locked(&ItError::Uncertain("lost".to_owned())));
        assert!(!write_locked(&ItError::Invalid("bad".to_owned())));
        assert!(!write_locked(&ItError::Unauthorized));
        assert!(!retryable(&ItError::Conflict("stale".to_owned())));
        assert!(retryable(&ItError::Uncertain("lost".to_owned())));
    }
    fn snap(can_apply: bool) -> AccessSnapshot {
        AccessSnapshot {
            subjects: Vec::new(),
            roles: Vec::new(),
            units: Vec::new(),
            permissions: Vec::new(),
            can_apply,
            authorizing_until: 0,
        }
    }

    fn empty_entries() -> Result<EntryPage, ItError> {
        Ok(EntryPage {
            items: Vec::new(),
            total: 0,
            next_cursor: None,
        })
    }

    fn empty_assignments() -> Result<AssignmentPage, ItError> {
        Ok(AssignmentPage { items: Vec::new() })
    }

    #[test]
    fn denied_probe_hides_section_from_picker() {
        let denied: Result<EntryPage, ItError> = Err(ItError::Unauthorized);
        let granted = empty_assignments();
        assert_eq!(
            section_grant(Section::Entries, Some(&denied), None, None, None),
            Grant::Denied
        );
        assert_eq!(
            section_grant(Section::Home, Some(&denied), Some(&granted), None, None),
            Grant::Denied
        );
        let open = open_sections(Some(&denied), Some(&granted), None, None);
        assert!(!open.contains(&Section::Entries));
        assert!(!open.contains(&Section::Home));
        assert!(open.contains(&Section::Assignments));
    }

    #[test]
    fn approval_grant_follows_probe() {
        let queue = ApprovalQueue {
            evaluated_at: 0,
            approvals: Vec::new(),
        };
        assert_eq!(approval_grant(Some(&Ok(queue))), Grant::Granted);
        assert_eq!(
            approval_grant(Some(&Err(ItError::Unauthorized))),
            Grant::Denied
        );
        assert_eq!(
            approval_grant(Some(&Err(ItError::Denied("no".to_owned())))),
            Grant::Denied
        );
        assert_eq!(approval_grant(Some(&Err(ItError::NotFound))), Grant::Denied);
        assert_eq!(
            approval_grant(Some(&Err(ItError::Unavailable("down".to_owned())))),
            Grant::Unknown
        );
        assert_eq!(
            approval_grant(Some(&Err(ItError::Invalid("bad".to_owned())))),
            Grant::Unknown
        );
        assert!(tile_open(Grant::Unknown));
        assert!(!tile_open(Grant::Denied));
        assert_eq!(approval_grant(None), Grant::Pending);
    }

    #[test]
    fn admin_grants_follow_probe() {
        let denied = ItError::Unauthorized;
        let missing = ItError::NotFound;
        let down = ItError::Unavailable("down".to_owned());
        assert_eq!(ai_grant(Some(&Err(denied.clone()))), Grant::Denied);
        assert_eq!(ai_grant(Some(&Err(missing.clone()))), Grant::Denied);
        assert_eq!(ai_grant(Some(&Err(down.clone()))), Grant::Unknown);
        assert_eq!(ai_grant(None), Grant::Pending);
        assert_eq!(
            notification_grant(Some(&Err(denied.clone()))),
            Grant::Denied
        );
        assert_eq!(
            notification_grant(Some(&Err(missing.clone()))),
            Grant::Denied
        );
        assert_eq!(notification_grant(Some(&Err(down.clone()))), Grant::Unknown);
        assert_eq!(notification_grant(None), Grant::Pending);
        assert_eq!(executive_grant(Some(&Err(denied.clone()))), Grant::Denied);
        assert_eq!(executive_grant(Some(&Err(missing.clone()))), Grant::Denied);
        assert_eq!(executive_grant(Some(&Err(down.clone()))), Grant::Unknown);
        assert_eq!(executive_grant(None), Grant::Pending);
        assert_eq!(readiness_grant(Some(&Err(denied.clone()))), Grant::Denied);
        assert_eq!(
            readiness_grant(Some(&Err(ItError::Invalid("bad".to_owned())))),
            Grant::Unknown
        );
        assert_eq!(readiness_grant(Some(&Err(missing.clone()))), Grant::Denied);
        assert_eq!(readiness_grant(Some(&Err(down.clone()))), Grant::Unknown);
        assert_eq!(readiness_grant(None), Grant::Pending);
        assert_eq!(usage_grant(Some(&Err(denied.clone()))), Grant::Denied);
        assert_eq!(usage_grant(Some(&Err(missing.clone()))), Grant::Denied);
        assert_eq!(usage_grant(Some(&Err(down.clone()))), Grant::Unknown);
        assert_eq!(usage_grant(None), Grant::Pending);
    }

    #[test]
    fn suite_open_starts_empty_without_probes() {
        assert!(suite_open(Probes::default()).is_empty());
        assert_eq!(
            suite_grant(Section::Usage, Probes::default()),
            Grant::Denied
        );
    }

    #[test]
    fn suite_grant_routes_approval_probe() {
        let queue = Ok(ApprovalQueue {
            evaluated_at: 0,
            approvals: Vec::new(),
        });
        let probes = Probes {
            approvals: Some(&queue),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Approvals, probes), Grant::Granted);
        assert!(suite_open(probes).contains(&Section::Approvals));
        let denied = Err(ItError::Unauthorized);
        let probes = Probes {
            approvals: Some(&denied),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Approvals, probes), Grant::Denied);
        assert!(!suite_open(probes).contains(&Section::Approvals));
        let down = Err(ItError::Unavailable("down".to_owned()));
        let probes = Probes {
            approvals: Some(&down),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Approvals, probes), Grant::Unknown);
        assert!(suite_open(probes).contains(&Section::Approvals));
    }

    #[test]
    fn suite_grant_routes_each_admin_section() {
        let ai_down: Result<AiOverview, ItError> =
            Err(ItError::Unavailable("down".to_owned()));
        let probes = Probes {
            ai: Some(&ai_down),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::AiProviders, probes), Grant::Unknown);
        let ntf_down: Result<PushSettings, ItError> =
            Err(ItError::Unavailable("down".to_owned()));
        let probes = Probes {
            notif: Some(&ntf_down),
            ..Default::default()
        };
        assert_eq!(
            suite_grant(Section::Notifications, probes),
            Grant::Unknown
        );
        let exc_down: Result<ExecutiveLibrary, ItError> =
            Err(ItError::Unavailable("down".to_owned()));
        let probes = Probes {
            exec: Some(&exc_down),
            ..Default::default()
        };
        assert_eq!(
            suite_grant(Section::ExecutiveReports, probes),
            Grant::Unknown
        );
        let rdy_down: Result<Readiness, ItError> =
            Err(ItError::Unavailable("down".to_owned()));
        let probes = Probes {
            ready: Some(&rdy_down),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Readiness, probes), Grant::Unknown);
    }

    #[test]
    fn suite_usage_needs_a_month() {
        let down = Err(ItError::Unavailable("down".to_owned()));
        let no_month = Probes {
            usage: Some(&down),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Usage, no_month), Grant::Denied);
        assert!(!suite_open(no_month).contains(&Section::Usage));
        let with_month = Probes {
            usage_month: "2026-12",
            usage: Some(&down),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Usage, with_month), Grant::Unknown);
        assert!(suite_open(with_month).contains(&Section::Usage));
    }

    #[test]
    fn suite_grant_keeps_legacy_sections_on_section_grant() {
        let denied = Err(ItError::Unauthorized);
        let probes = Probes {
            entries: Some(&denied),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Entries, probes), Grant::Denied);
        assert!(!suite_open(probes).contains(&Section::Entries));
        let granted = Ok(EntryPage {
            items: Vec::new(),
            total: 0,
            next_cursor: None,
        });
        let probes = Probes {
            entries: Some(&granted),
            ..Default::default()
        };
        assert_eq!(suite_grant(Section::Entries, probes), Grant::Granted);
        assert!(suite_open(probes).contains(&Section::Entries));
    }

    #[test]
    fn bangkok_month_uses_plus_seven_boundary() {
        assert_eq!(bangkok_month_at(0), "1970-01");
        assert_eq!(bangkok_month_at(951_782_400), "2000-02");
        assert_eq!(bangkok_month_at(1_704_041_999), "2023-12");
        assert_eq!(bangkok_month_at(1_704_042_000), "2024-01");
        assert_eq!(bangkok_month_at(1_704_067_200), "2024-01");
    }

    #[test]
    fn home_opens_only_when_both_lists_grant() {
        let ent = empty_entries();
        let asg = empty_assignments();
        assert_eq!(
            section_grant(Section::Home, Some(&ent), Some(&asg), None, None),
            Grant::Granted
        );
        assert_eq!(
            section_grant(Section::Home, Some(&ent), None, None, None),
            Grant::Pending
        );
        let down: Result<AssignmentPage, ItError> = Err(ItError::Unavailable("down".to_owned()));
        assert_eq!(
            section_grant(Section::Home, Some(&ent), Some(&down), None, None),
            Grant::Unknown
        );
        assert_eq!(
            section_grant(Section::Assignments, Some(&ent), Some(&down), None, None),
            Grant::Unknown
        );
        assert!(open_sections(Some(&ent), Some(&down), None, None).contains(&Section::Assignments));
    }

    #[test]
    fn access_setup_opens_only_with_server_can_apply() {
        assert_eq!(
            section_grant(
                Section::AccessSetup,
                None,
                None,
                None,
                Some(&Ok(snap(true)))
            ),
            Grant::Granted
        );
        assert_eq!(
            section_grant(
                Section::AccessSetup,
                None,
                None,
                None,
                Some(&Ok(snap(false)))
            ),
            Grant::Denied
        );
        let down: Result<AccessSnapshot, ItError> = Err(ItError::Unavailable("down".to_owned()));
        assert_eq!(
            section_grant(Section::AccessSetup, None, None, None, Some(&down)),
            Grant::Unknown
        );
        assert_eq!(
            section_grant(Section::AccessSetup, None, None, None, None),
            Grant::Pending
        );
        assert!(
            !open_sections(None, None, None, Some(&Ok(snap(false))))
                .contains(&Section::AccessSetup)
        );
    }

    #[test]
    fn access_setup_revoked_errors_deny_and_match_reload_set() {
        assert!(grant_revoked(&ItError::Unauthorized));
        assert!(grant_revoked(&ItError::Denied("revoked".to_owned())));
        assert!(grant_revoked(&ItError::NotFound));
        assert!(!grant_revoked(&ItError::Unavailable("down".to_owned())));
        assert!(!grant_revoked(&ItError::Invalid("bad".to_owned())));
        assert!(!grant_revoked(&ItError::Conflict("stale".to_owned())));
        assert!(!grant_revoked(&ItError::Uncertain("lost".to_owned())));
        for error in [
            ItError::Unauthorized,
            ItError::Denied("revoked".to_owned()),
            ItError::NotFound,
        ] {
            let denied: Result<AccessSnapshot, ItError> = Err(error);
            assert_eq!(
                section_grant(Section::AccessSetup, None, None, None, Some(&denied)),
                Grant::Denied
            );
            assert!(
                !open_sections(None, None, None, Some(&denied)).contains(&Section::AccessSetup)
            );
        }
    }

    fn empty_agents() -> Result<AgentPage, ItError> {
        Ok(AgentPage {
            catalog: Vec::new(),
            versions: Vec::new(),
            pools: Vec::new(),
            assignments: Vec::new(),
            invocations: Vec::new(),
            sessions: Vec::new(),
        })
    }

    #[test]
    fn agents_open_only_from_the_agents_probe() {
        let denied: Result<AgentPage, ItError> = Err(ItError::Unauthorized);
        let granted = empty_agents();
        assert_eq!(
            section_grant(Section::Agents, None, None, Some(&denied), None),
            Grant::Denied
        );
        assert_eq!(
            section_grant(Section::Agents, None, None, Some(&granted), None),
            Grant::Granted
        );
        assert_eq!(
            section_grant(Section::Agents, None, None, None, None),
            Grant::Pending
        );
        let ent = empty_entries();
        let asg = empty_assignments();
        assert!(
            open_sections(Some(&ent), Some(&asg), Some(&granted), None).contains(&Section::Agents)
        );
        assert!(
            !open_sections(Some(&ent), Some(&asg), Some(&denied), None).contains(&Section::Agents)
        );
        assert_eq!(
            section_grant(Section::Home, Some(&ent), Some(&asg), Some(&denied), None),
            Grant::Granted
        );
    }

    fn sample_page() -> AgentPage {
        AgentPage {
            catalog: Vec::new(),
            versions: vec![AgentVersion {
                id: "v-1".to_owned(),
                agent_id: "ag-1".to_owned(),
                agent_name: "Helper".to_owned(),
                version_number: 2,
                status: "approved".to_owned(),
                version: 1,
                created_at: 0,
                updated_at: 0,
            }],
            pools: vec![AgentPool {
                id: "pool-1".to_owned(),
                name: "Ops".to_owned(),
                status: "active".to_owned(),
                version: 1,
                members: vec!["u-1".to_owned()],
                created_at: 0,
                updated_at: 0,
            }],
            assignments: vec![AgentAssign {
                id: "asg-1".to_owned(),
                agent_version_id: "v-1".to_owned(),
                version_number: 2,
                agent_name: "Helper".to_owned(),
                pool_id: "pool-1".to_owned(),
                user_id: String::new(),
                scope_path: "/holdings/acme".to_owned(),
                status: "active".to_owned(),
                effective_status: "active".to_owned(),
                version: 1,
                created_at: 0,
                updated_at: 0,
            }],
            invocations: vec![AgentInvocation {
                id: "inv-1".to_owned(),
                session_id: "sess-1".to_owned(),
                turn_id: "turn-1".to_owned(),
                user_id: "u-1".to_owned(),
                agent_version_id: "v-1".to_owned(),
                outcome: "succeeded".to_owned(),
                input_tokens: Some(3),
                output_tokens: None,
                created_at: 0,
            }],
            sessions: vec![AgentSession {
                id: "sess-1".to_owned(),
                user_id: "u-1".to_owned(),
                assignment_id: "iam-1".to_owned(),
                agent_assignment_id: "asg-1".to_owned(),
                conversation_key: "conv-1".to_owned(),
                generation: 1,
                status: "active".to_owned(),
                effective_status: "expired".to_owned(),
                expires_at: 0,
                last_used_at: 0,
                created_at: 0,
                updated_at: 0,
            }],
        }
    }

    #[test]
    fn picked_projection_rejects_late_previous_record() {
        let mut first = sample_assignment(true, 3);
        first.id = "as-1".to_owned();
        let mut second = sample_assignment(true, 3);
        second.id = "as-2".to_owned();
        assert_eq!(picked_assignment("as-1", Some(&first)), Some(&first));
        assert_eq!(picked_assignment("as-2", Some(&second)), Some(&second));
        assert_eq!(picked_assignment("as-2", Some(&first)), None);
        assert_eq!(picked_assignment("as-2", None), None);
        let mut first_agent = sample_agent_assign("active", 3);
        first_agent.id = "aga-1".to_owned();
        let mut second_agent = sample_agent_assign("active", 3);
        second_agent.id = "aga-2".to_owned();
        let first_detail = AgentDetail::Assignment(first_agent);
        let second_detail = AgentDetail::Assignment(second_agent);
        assert_eq!(
            picked_agent(AgentKind::Assignment, "aga-1", Some(&first_detail)),
            Some(&first_detail)
        );
        assert_eq!(
            picked_agent(AgentKind::Assignment, "aga-2", Some(&second_detail)),
            Some(&second_detail)
        );
        assert_eq!(
            picked_agent(AgentKind::Assignment, "aga-2", Some(&first_detail)),
            None
        );
        assert_eq!(
            picked_agent(AgentKind::Pool, "aga-1", Some(&first_detail)),
            None
        );
        assert_eq!(picked_agent(AgentKind::Assignment, "aga-2", None), None);
    }

    #[test]
    fn agent_rows_filter_and_pick_by_kind() {
        let page = sample_page();
        let versions = agent_rows(AgentKind::Version, &page);
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].title, "Helper");
        assert_eq!(versions[0].tag, "approved");
        assert_eq!(page.count(AgentKind::Pool), 1);
        assert_eq!(visible_agent_rows(AgentKind::Pool, &page, "ops").len(), 1);
        assert_eq!(
            visible_agent_rows(AgentKind::Pool, &page, "missing").len(),
            0
        );
        assert_eq!(
            visible_agent_rows(AgentKind::Session, &page, "EXPIRED").len(),
            1
        );
        assert_eq!(
            pick_agent(&page, AgentKind::Invocation, "inv-1"),
            Pick::Show("inv-1".to_owned())
        );
        assert_eq!(
            pick_agent(&page, AgentKind::Invocation, "gone"),
            Pick::Missing("gone".to_owned())
        );
        assert_eq!(AgentKind::parse("agent_session"), Some(AgentKind::Session));
        assert_eq!(AgentKind::parse("session"), None);
    }

    #[test]
    fn step_in_wraps_within_open_sections() {
        let list = vec![Section::Entries, Section::AccessSetup];
        assert_eq!(
            step_in(&list, Section::Entries, true),
            Some(Section::AccessSetup)
        );
        assert_eq!(
            step_in(&list, Section::AccessSetup, true),
            Some(Section::Entries)
        );
        assert_eq!(
            step_in(&list, Section::Entries, false),
            Some(Section::AccessSetup)
        );
        assert_eq!(step_in(&[], Section::Home, true), None);
    }

    #[test]
    fn restore_section_falls_back_when_selection_revoked() {
        let open = vec![
            Section::Entries,
            Section::Assignments,
            Section::Usage,
        ];
        assert_eq!(
            restore_section(&open, Section::Assignments),
            Some(Section::Assignments)
        );
        assert_eq!(restore_section(&open, Section::Home), Some(Section::Entries));
        assert_eq!(restore_section(&[], Section::Home), None);
        assert_eq!(step_in(&open, Section::Home, true), Some(Section::Entries));
        assert_eq!(step_in(&open, Section::Home, false), Some(Section::Usage));
    }

    #[test]
    fn denied_tiles_stay_closed_and_unknown_sections_retry_without_mounting() {
        assert!(!tile_open(Grant::Denied));
        assert!(tile_open(Grant::Pending));
        assert!(tile_open(Grant::Granted));
        assert!(tile_open(Grant::Unknown));
        assert!(section_open(Grant::Granted));
        assert!(!section_open(Grant::Pending));
        assert!(!section_open(Grant::Denied));
        assert!(!section_open(Grant::Unknown));
        assert!(section_retry(Grant::Unknown));
        assert!(!section_retry(Grant::Pending));
        assert!(!section_retry(Grant::Granted));
        assert!(!section_retry(Grant::Denied));
    }

    #[test]
    fn open_sections_empty_while_probes_pending() {
        assert!(open_sections(None, None, None, None).is_empty());
        assert_eq!(
            section_grant(Section::Home, None, None, None, None),
            Grant::Pending
        );
        assert_eq!(
            section_grant(Section::Entries, None, None, None, None),
            Grant::Pending
        );
    }

    #[test]
    fn open_sections_empty_when_every_probe_denies() {
        let ent: Result<EntryPage, ItError> = Err(ItError::Unauthorized);
        let asg: Result<AssignmentPage, ItError> = Err(ItError::Unauthorized);
        let agt: Result<AgentPage, ItError> = Err(ItError::NotFound);
        assert!(
            open_sections(Some(&ent), Some(&asg), Some(&agt), Some(&Ok(snap(false)))).is_empty()
        );
    }

    #[test]
    fn not_found_probe_denies_its_section() {
        let ent: Result<EntryPage, ItError> = Err(ItError::NotFound);
        assert_eq!(
            section_grant(Section::Entries, Some(&ent), None, None, None),
            Grant::Denied
        );
        assert!(!open_sections(Some(&ent), None, None, None).contains(&Section::Entries));
        assert!(!open_sections(Some(&ent), None, None, None).contains(&Section::Home));
    }

    #[test]
    fn home_grants_only_when_entries_and_assignments_grant() {
        let ent = empty_entries();
        let asg = empty_assignments();
        assert_eq!(
            section_grant(Section::Home, Some(&ent), Some(&asg), None, None),
            Grant::Granted
        );
        assert_eq!(
            section_grant(Section::Home, Some(&ent), None, None, None),
            Grant::Pending
        );
        assert_eq!(
            section_grant(Section::Home, None, Some(&asg), None, None),
            Grant::Pending
        );
    }

    #[test]
    fn apply_blocked_while_attempt_pending_or_failed_present() {
        let held = HeldApply {
            token: "preview-token".to_owned(),
            key: "it-access-0123456789abcdef0123456789abcdef".to_owned(),
        };
        assert!(apply_blocked(&Some(held), &None));
        assert!(apply_blocked(
            &None,
            &Some(ItError::Invalid("bad change".to_owned()))
        ));
        assert!(apply_blocked(
            &None,
            &Some(ItError::Uncertain("lost".to_owned()))
        ));
        assert!(!apply_blocked(&None, &None));
    }

    #[test]
    fn uncertain_apply_replays_original_held_identity() {
        let held = HeldApply {
            token: "preview-token".to_owned(),
            key: "it-access-0123456789abcdef0123456789abcdef".to_owned(),
        };
        assert!(apply_replayable(
            &Some(ItError::Uncertain("lost".to_owned())),
            &Some(held.clone())
        ));
        assert!(apply_replayable(
            &Some(ItError::Unavailable("down".to_owned())),
            &Some(held.clone())
        ));
        assert!(!apply_replayable(
            &Some(ItError::Conflict("stale".to_owned())),
            &Some(held.clone())
        ));
        assert!(!apply_replayable(
            &Some(ItError::Invalid("bad".to_owned())),
            &Some(held.clone())
        ));
        assert!(!apply_replayable(
            &Some(ItError::Uncertain("lost".to_owned())),
            &None
        ));
        assert!(!apply_replayable(&None, &Some(held)));
    }

    #[test]
    fn uncertain_copy_allows_retry_only_when_replayable() {
        let (title, body) = uncertain_copy(true);
        assert!(title.contains("retry this change safely"));
        assert!(!title.contains("Do not submit"));
        assert!(!body.contains("Do not submit"));
        assert!(body.contains("will not apply it twice"));
        let (title, body) = uncertain_copy(false);
        assert!(title.contains("Do not submit again yet"));
        assert!(body.contains("still missing"));
    }

    #[test]
    fn uncertain_detail_hidden_when_replayable() {
        let message = "apply result could not be read; reload access setup before trying again";
        assert_eq!(uncertain_detail(message, true), None);
        assert_eq!(uncertain_detail(message, false), Some(message));
        assert_eq!(uncertain_detail("", false), None);
        assert_eq!(uncertain_detail("", true), None);
    }

    #[test]
    fn revoke_blocked_while_pending_or_write_locked() {
        assert!(revoke_blocked(&Some("attempt".to_owned()), &None));
        assert!(revoke_blocked(
            &None::<String>,
            &Some(ItError::Uncertain("lost".to_owned()))
        ));
        assert!(revoke_blocked(
            &None::<String>,
            &Some(ItError::Unavailable("offline".to_owned()))
        ));
        assert!(revoke_blocked(
            &None::<String>,
            &Some(ItError::Conflict("stale".to_owned()))
        ));
        assert!(!revoke_blocked(
            &None::<String>,
            &Some(ItError::Invalid("bad reason".to_owned()))
        ));
        assert!(!revoke_blocked(&None::<String>, &None));
    }

    #[test]
    fn list_blocked_when_access_revoked_or_unavailable() {
        assert!(list_blocked(&ItError::Unauthorized));
        assert!(list_blocked(&ItError::Denied("revoked".to_owned())));
        assert!(list_blocked(&ItError::NotFound));
        assert!(list_blocked(&ItError::Unavailable("down".to_owned())));
        assert!(!list_blocked(&ItError::Invalid("bad".to_owned())));
        assert!(!list_blocked(&ItError::Conflict("stale".to_owned())));
        assert!(!list_blocked(&ItError::Uncertain("lost".to_owned())));
    }
}

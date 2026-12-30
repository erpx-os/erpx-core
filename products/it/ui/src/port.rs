use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::legal_wire::scoped_headers;
use erpx_client::wire::{
    command_key, cursor_suffix, error_code, error_message, escape, valid_command_key,
};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
use serde_json::Value;

use crate::ai_admin::{
    AiAdminPort, AiConnectionInput, AiDiscovery, AiDiscoveryInput, AiFut, AiOverview,
    AiSaveReceipt, AiSelectionInput, AiTestReceipt, AiVersionReceipt, HttpAiAdminPort,
};
use crate::approvals::{
    ApprovalEvidence, ApprovalPort, ApprovalQueue, HttpApprovalPort, RerouteInput, RerouteReceipt,
    ctx_stamp, evidence_query_ok, map_status, parse_evidence, parse_queue,
};
use crate::executive::{
    ExecutiveFut, ExecutiveLibrary, ExecutivePort, HttpExecutivePort, PreviewContextChoice,
    Recipient, ReportData, ReportView, SaveRequest, SharePreview, ShareRequest,
};
use crate::notifications::{
    HttpNotificationsPort, NotificationPort, PushFut, PushPreferenceInput, PushSettings,
};
use crate::readiness::{
    Feature, PlatformHealth, Readiness, ReadinessPort, RolloutReceipt, feature_of, health_of,
    is_pilot, readiness_of, rollout_ok,
};
use crate::directory::{
    DirChange, DirConnection, DirConnectionInput, DirFut, DirJob, DirPreview, DirReceipt,
    DirRefresh, DirSaveReceipt, DirSubmit, DirTestReceipt, DirectoryData, DirectoryPort,
    HttpDirectoryPort,
};
use crate::gpo::{
    GpoFut, GpoOverview, GpoPolicyInput, GpoPort, GpoPreview, GpoReceipt, HttpGpoPort,
};
use crate::resources::{
    HttpResourcesPort, ResApply, ResFut, ResOperation, ResPreview, ResProvisioning, ResReceipt,
    ResourcesData, ResourcesPort,
};
use crate::settings::{
    HttpSettingsPort, MappingProposal, SetFut, SetReceipt, SettingsData, SettingsPort,
};
use crate::usage::{HttpUsagePort, UsageFut, UsagePort, UsageReport};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub email: String,
    pub user_id: String,
    pub person_id: String,
    pub connection_id: String,
    pub external_id: String,
    pub source: String,
    pub status: String,
    pub account: String,
    pub sync: String,
    pub access_status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    pub id: String,
    pub user_id: String,
    pub role: String,
    pub scope_kind: String,
    pub source: String,
    pub version: i64,
    pub active: bool,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub scope_node_id: Option<String>,
    pub valid_from: i64,
    pub valid_until: i64,
    pub revoked_at: Option<i64>,
    pub person_id: Option<String>,
    pub connection_id: Option<String>,
    pub identity_status: Option<String>,
    pub login_policy: Option<String>,
    pub group_name: Option<String>,
    pub connection_status: Option<String>,
    pub directory_enabled: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryDetail {
    pub entry: Entry,
    pub assignments: Vec<Assignment>,
    pub linked: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryPage {
    pub items: Vec<Entry>,
    pub total: i64,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentPage {
    pub items: Vec<Assignment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentKind {
    Version,
    Pool,
    Assignment,
    Invocation,
    Session,
}

impl AgentKind {
    pub const ALL: [AgentKind; 5] = [
        AgentKind::Version,
        AgentKind::Pool,
        AgentKind::Assignment,
        AgentKind::Invocation,
        AgentKind::Session,
    ];

    pub fn parse(segment: &str) -> Option<Self> {
        match segment {
            "agent_version" => Some(Self::Version),
            "agent_pool" => Some(Self::Pool),
            "agent_assignment" => Some(Self::Assignment),
            "agent_invocation" => Some(Self::Invocation),
            "agent_session" => Some(Self::Session),
            _ => None,
        }
    }

    pub fn segment(self) -> &'static str {
        match self {
            Self::Version => "agent_version",
            Self::Pool => "agent_pool",
            Self::Assignment => "agent_assignment",
            Self::Invocation => "agent_invocation",
            Self::Session => "agent_session",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Version => "Version",
            Self::Pool => "Pool",
            Self::Assignment => "Assignment",
            Self::Invocation => "Invocation",
            Self::Session => "Session",
        }
    }

    pub fn plural(self) -> &'static str {
        match self {
            Self::Version => "agent versions",
            Self::Pool => "agent pools",
            Self::Assignment => "agent assignments",
            Self::Invocation => "agent invocations",
            Self::Session => "agent sessions",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentCatalog {
    pub id: String,
    pub name: String,
    pub status: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentVersion {
    pub id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub version_number: i64,
    pub status: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentPool {
    pub id: String,
    pub name: String,
    pub status: String,
    pub version: i64,
    pub members: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentAssign {
    pub id: String,
    pub agent_version_id: String,
    pub version_number: i64,
    pub agent_name: String,
    pub pool_id: String,
    pub user_id: String,
    pub scope_path: String,
    pub status: String,
    pub effective_status: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentInvocation {
    pub id: String,
    pub session_id: String,
    pub turn_id: String,
    pub user_id: String,
    pub agent_version_id: String,
    pub outcome: String,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSession {
    pub id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub agent_assignment_id: String,
    pub conversation_key: String,
    pub generation: i64,
    pub status: String,
    pub effective_status: String,
    pub expires_at: i64,
    pub last_used_at: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentDetail {
    Version(AgentVersion),
    Pool(AgentPool),
    Assignment(AgentAssign),
    Invocation(AgentInvocation),
    Session(AgentSession),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentPage {
    pub catalog: Vec<AgentCatalog>,
    pub versions: Vec<AgentVersion>,
    pub pools: Vec<AgentPool>,
    pub assignments: Vec<AgentAssign>,
    pub invocations: Vec<AgentInvocation>,
    pub sessions: Vec<AgentSession>,
}

impl AgentPage {
    pub fn count(&self, kind: AgentKind) -> usize {
        match kind {
            AgentKind::Version => self.versions.len(),
            AgentKind::Pool => self.pools.len(),
            AgentKind::Assignment => self.assignments.len(),
            AgentKind::Invocation => self.invocations.len(),
            AgentKind::Session => self.sessions.len(),
        }
    }
}

pub fn agent_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && !id.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessSubject {
    pub id: String,
    pub name: String,
    pub email: String,
    pub kind: String,
    pub status: String,
    pub has_user: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRole {
    pub id: String,
    pub name: String,
    pub revision: i64,
    pub built_in: bool,
    pub permissions: Vec<String>,
    pub grantable_permissions: Vec<String>,
    pub scopes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessUnit {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessPermission {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessSnapshot {
    pub subjects: Vec<AccessSubject>,
    pub roles: Vec<AccessRole>,
    pub units: Vec<AccessUnit>,
    pub permissions: Vec<AccessPermission>,
    pub can_apply: bool,
    pub authorizing_until: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessPreview {
    pub token: String,
    pub summary: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessReceipt {
    pub id: String,
    pub assignment_id: Option<String>,
    pub invitation_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItError {
    Unauthorized,
    Denied(String),
    NotFound,
    Unavailable(String),
    Invalid(String),
    Conflict(String),
    Uncertain(String),
}

impl fmt::Display for ItError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ItError::Unauthorized => write!(f, "unauthorized"),
            ItError::Denied(message) => write!(f, "denied: {message}"),
            ItError::NotFound => write!(f, "not found"),
            ItError::Unavailable(message) => write!(f, "unavailable: {message}"),
            ItError::Invalid(message) => write!(f, "invalid request: {message}"),
            ItError::Conflict(message) => write!(f, "conflict: {message}"),
            ItError::Uncertain(message) => write!(f, "uncertain result: {message}"),
        }
    }
}

impl std::error::Error for ItError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait ItPort: Send + Sync {
    fn list_entries<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, EntryPage>;
    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>>;
    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage>;
    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>>;

    fn revoke_assignment<'a>(
        &'a self,
        assignment: &'a Assignment,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (assignment, reason, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "revoke is not available on this access path".to_owned(),
            ))
        })
    }

    fn get_access_snapshot<'a>(&'a self) -> Fut<'a, AccessSnapshot> {
        Box::pin(async {
            Err(ItError::Invalid(
                "access setup is not available on this access path".to_owned(),
            ))
        })
    }

    fn preview_access_change<'a>(&'a self, change: &'a Value) -> Fut<'a, AccessPreview> {
        let _ = change;
        Box::pin(async {
            Err(ItError::Invalid(
                "access setup is not available on this access path".to_owned(),
            ))
        })
    }

    fn apply_access_change<'a>(&'a self, token: &'a str, key: &'a str) -> Fut<'a, AccessReceipt> {
        let _ = (token, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "access setup is not available on this access path".to_owned(),
            ))
        })
    }

    fn list_agents<'a>(&'a self) -> Fut<'a, AgentPage> {
        Box::pin(async {
            Err(ItError::Invalid(
                "agents are not available on this access path".to_owned(),
            ))
        })
    }

    fn get_agent_record<'a>(
        &'a self,
        _kind: AgentKind,
        _id: &'a str,
    ) -> Fut<'a, Option<AgentDetail>> {
        Box::pin(async {
            Err(ItError::Invalid(
                "agents are not available on this access path".to_owned(),
            ))
        })
    }

    fn revoke_agent_assignment<'a>(
        &'a self,
        assign: &'a AgentAssign,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (assign, reason, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "agents are not available on this access path".to_owned(),
            ))
        })
    }

    fn list_approvals<'a>(&'a self) -> Fut<'a, ApprovalQueue> {
        Box::pin(async {
            Err(ItError::Invalid(
                "approvals are not available on this access path".to_owned(),
            ))
        })
    }

    fn get_approval_evidence<'a>(
        &'a self,
        kind: &'a str,
        record_id: &'a str,
    ) -> Fut<'a, ApprovalEvidence> {
        let _ = (kind, record_id);
        Box::pin(async {
            Err(ItError::Invalid(
                "approvals are not available on this access path".to_owned(),
            ))
        })
    }

    fn reroute_approval<'a>(
        &'a self,
        input: &'a RerouteInput,
        key: &'a str,
    ) -> Fut<'a, RerouteReceipt> {
        let _ = (input, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "approval reroute is not available on this access path".to_owned(),
            ))
        })
    }

    fn approval_scope_stamp(&self) -> String {
        String::new()
    }

    fn ai_overview<'a>(&'a self) -> Fut<'a, AiOverview> {
        Box::pin(async {
            Err(ItError::Invalid(
                "AI admin is not available on this access path".to_owned(),
            ))
        })
    }

    fn ai_discover<'a>(&'a self, input: &'a AiDiscoveryInput) -> Fut<'a, AiDiscovery> {
        let _ = input;
        Box::pin(async {
            Err(ItError::Invalid(
                "AI admin is not available on this access path".to_owned(),
            ))
        })
    }

    fn ai_save<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a AiConnectionInput,
        key: &'a str,
    ) -> Fut<'a, AiSaveReceipt> {
        let _ = (id, input, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "AI admin is not available on this access path".to_owned(),
            ))
        })
    }

    fn ai_test<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, AiTestReceipt> {
        let _ = (id, expected_version, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "AI admin is not available on this access path".to_owned(),
            ))
        })
    }

    fn ai_activate<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, AiVersionReceipt> {
        let _ = (id, expected_version, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "AI admin is not available on this access path".to_owned(),
            ))
        })
    }

    fn ai_set_disabled<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        disable_uses: bool,
        remove: bool,
        key: &'a str,
    ) -> Fut<'a, AiVersionReceipt> {
        let _ = (id, expected_version, disable_uses, remove, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "AI admin is not available on this access path".to_owned(),
            ))
        })
    }

    fn ai_select<'a>(&'a self, input: &'a AiSelectionInput, key: &'a str) -> Fut<'a, i64> {
        let _ = (input, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "AI admin is not available on this access path".to_owned(),
            ))
        })
    }

    fn get_notification_settings<'a>(&'a self) -> Fut<'a, PushSettings> {
        Box::pin(async {
            Err(ItError::Invalid(
                "notification settings are not available on this access path".to_owned(),
            ))
        })
    }

    fn save_notification_preferences<'a>(
        &'a self,
        input: &'a PushPreferenceInput,
        key: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (input, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "notification settings are not available on this access path".to_owned(),
            ))
        })
    }

    fn notification_scope_stamp(&self) -> String {
        String::new()
    }

    fn list_executive_reports<'a>(&'a self) -> Fut<'a, ExecutiveLibrary> {
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }

    fn get_executive_report<'a>(&'a self, report_id: &'a str) -> Fut<'a, ReportView> {
        let _ = report_id;
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }

    fn get_executive_data<'a>(&'a self, report_id: &'a str) -> Fut<'a, ReportData> {
        let _ = report_id;
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }

    fn search_executive_recipients<'a>(
        &'a self,
        report_id: &'a str,
        query: &'a str,
    ) -> Fut<'a, Vec<Recipient>> {
        let _ = (report_id, query);
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }

    fn get_executive_preview_contexts<'a>(
        &'a self,
        report_id: &'a str,
        recipient_id: &'a str,
    ) -> Fut<'a, Vec<PreviewContextChoice>> {
        let _ = (report_id, recipient_id);
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }

    fn create_executive_report<'a>(&'a self, title: &'a str, key: &'a str) -> Fut<'a, String> {
        let _ = (title, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }

    fn preview_executive_share<'a>(&'a self, request: &'a ShareRequest) -> Fut<'a, SharePreview> {
        let _ = request;
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }

    fn share_executive_report<'a>(
        &'a self,
        request: &'a ShareRequest,
        key: &'a str,
    ) -> Fut<'a, String> {
        let _ = (request, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }

    fn revoke_executive_share<'a>(
        &'a self,
        report_id: &'a str,
        share_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, String> {
        let _ = (report_id, share_id, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }

    fn save_executive_report<'a>(
        &'a self,
        request: &'a SaveRequest,
        key: &'a str,
    ) -> Fut<'a, i64> {
        let _ = (request, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }

    fn restore_executive_report<'a>(
        &'a self,
        report_id: &'a str,
        version: i64,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, i64> {
        let _ = (report_id, version, expected_version, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }

    fn executive_scope_stamp(&self) -> String {
        String::new()
    }

    fn readiness_scope_stamp(&self) -> String {
        String::new()
    }

    fn get_readiness<'a>(&'a self) -> Fut<'a, Readiness> {
        Box::pin(async {
            Err(ItError::Invalid(
                "readiness is not available on this access path".to_owned(),
            ))
        })
    }

    fn list_pilot_features<'a>(&'a self) -> Fut<'a, Vec<Feature>> {
        Box::pin(async {
            Err(ItError::Invalid(
                "readiness is not available on this access path".to_owned(),
            ))
        })
    }

    fn set_pilot_rollout<'a>(
        &'a self,
        feature: &'a Feature,
        state: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RolloutReceipt> {
        let _ = (feature, state, reason, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "readiness is not available on this access path".to_owned(),
            ))
        })
    }

    fn get_platform_health<'a>(&'a self) -> Fut<'a, PlatformHealth> {
        Box::pin(async {
            Err(ItError::Invalid(
                "readiness is not available on this access path".to_owned(),
            ))
        })
    }

    fn get_usage<'a>(&'a self, month: &'a str) -> Fut<'a, UsageReport> {
        let _ = month;
        Box::pin(async {
            Err(ItError::Invalid(
                "usage is not available on this access path".to_owned(),
            ))
        })
    }

    fn get_platform_usage<'a>(
        &'a self,
        month: &'a str,
        holding_id: Option<&'a str>,
    ) -> Fut<'a, UsageReport> {
        let _ = (month, holding_id);
        Box::pin(async {
            Err(ItError::Invalid(
                "usage is not available on this access path".to_owned(),
            ))
        })
    }

    fn usage_scope_stamp(&self) -> String {
        String::new()
    }

    fn list_directory<'a>(&'a self) -> DirFut<'a, DirectoryData> {
        Box::pin(async {
            Err(ItError::Invalid(
                "directory is not available on this access path".to_owned(),
            ))
        })
    }

    fn retry_job<'a>(&'a self, job: &'a DirJob, key: &'a str) -> DirFut<'a, DirReceipt> {
        let _ = (job, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn cancel_job<'a>(&'a self, job: &'a DirJob, key: &'a str) -> DirFut<'a, DirReceipt> {
        let _ = (job, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn refresh_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirRefresh> {
        let _ = (connection, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn configure_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        write_enabled: bool,
        key: &'a str,
    ) -> DirFut<'a, bool> {
        let _ = (connection, write_enabled, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn preview_directory_change<'a>(&'a self, change: &'a DirChange) -> DirFut<'a, DirPreview> {
        let _ = change;
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn submit_directory_change<'a>(
        &'a self,
        change: &'a DirChange,
        token: &'a str,
        direct: bool,
        key: &'a str,
    ) -> DirFut<'a, DirSubmit> {
        let _ = (change, token, direct, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn apply_directory_review<'a>(
        &'a self,
        job: &'a DirJob,
        decision: &'a str,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        let _ = (job, decision, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn save_directory_connection<'a>(
        &'a self,
        input: &'a DirConnectionInput,
        key: &'a str,
    ) -> DirFut<'a, DirSaveReceipt> {
        let _ = (input, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory connection actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn test_directory_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirTestReceipt> {
        let _ = (connection, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory connection actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn activate_directory_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        let _ = (connection, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory connection actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn disable_directory_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        let _ = (connection, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory connection actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn directory_scope_stamp(&self) -> String {
        String::new()
    }

    fn list_resources<'a>(&'a self) -> ResFut<'a, ResourcesData> {
        Box::pin(async {
            Err(ItError::Invalid(
                "resources are not available on this access path".to_owned(),
            ))
        })
    }

    fn retry_operation<'a>(
        &'a self,
        operation: &'a ResOperation,
        key: &'a str,
    ) -> ResFut<'a, ResReceipt> {
        let _ = (operation, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "resource work actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn preview_provisioning<'a>(
        &'a self,
        input: &'a ResProvisioning,
    ) -> ResFut<'a, ResPreview> {
        let _ = input;
        Box::pin(async {
            Err(ItError::Invalid(
                "resource work actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn apply_provisioning<'a>(
        &'a self,
        input: &'a ResProvisioning,
        token: &'a str,
        key: &'a str,
    ) -> ResFut<'a, ResApply> {
        let _ = (input, token, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "resource work actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn resources_scope_stamp(&self) -> String {
        String::new()
    }

    fn list_settings<'a>(&'a self) -> SetFut<'a, SettingsData> {
        Box::pin(async {
            Err(ItError::Invalid(
                "settings are not available on this access path".to_owned(),
            ))
        })
    }

    fn propose_mapping<'a>(
        &'a self,
        proposal: &'a MappingProposal,
        key: &'a str,
    ) -> SetFut<'a, SetReceipt> {
        let _ = (proposal, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "settings actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn settings_scope_stamp(&self) -> String {
        String::new()
    }

    fn list_gpo_overview<'a>(&'a self) -> GpoFut<'a, GpoOverview> {
        Box::pin(async {
            Err(ItError::Invalid(
                "policies are not available on this access path".to_owned(),
            ))
        })
    }

    fn preview_gpo_policy<'a>(&'a self, input: &'a GpoPolicyInput) -> GpoFut<'a, GpoPreview> {
        let _ = input;
        Box::pin(async {
            Err(ItError::Invalid(
                "policy actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn publish_gpo_policy<'a>(
        &'a self,
        input: &'a GpoPolicyInput,
        token: &'a str,
        key: &'a str,
    ) -> GpoFut<'a, GpoReceipt> {
        let _ = (input, token, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "policy actions are not available on this access path".to_owned(),
            ))
        })
    }

    fn gpo_scope_stamp(&self) -> String {
        String::new()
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

const SERVER_ONLY_HEADERS: [&str; 4] = [
    "x-erpx-context-user",
    "x-erpx-context-permissions",
    "x-erpx-context-scope-kind",
    "x-erpx-context-scope-node",
];

const IDENTITY_HEADERS: [&str; 4] = [
    "x-erpx-requested-company",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
];

const STALE_RECORD_HEADERS: [&str; 1] = ["x-erpx-context-record"];

pub struct HttpReadinessPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    origin: Option<String>,
    platform_base: Option<String>,
    transport: T,
}

impl<T: Transport> HttpReadinessPort<T> {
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
            origin: None,
            platform_base: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn scope_stamp(&self) -> String {
        ctx_stamp(&self.slug, self.context.as_ref())
    }

    pub fn with_origin(mut self, origin: impl Into<String>) -> Self {
        self.origin = Some(origin.into());
        self
    }

    pub fn with_platform_base(mut self, base: impl Into<String>) -> Self {
        self.platform_base = Some(base.into().trim_end_matches('/').to_owned());
        self
    }

    fn send_headers(&self, holding_scoped: bool) -> Vec<(String, String)> {
        let mut scoped_out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                !CTX_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
                    && !(holding_scoped
                        && (name.eq_ignore_ascii_case("x-erpx-context-branch")
                            || name.eq_ignore_ascii_case("x-erpx-context-department")))
            })
            .cloned()
            .collect();
        if let Some(context) = &self.context {
            scoped_out.push((
                "x-erpx-context-company".to_owned(),
                context.company().to_owned(),
            ));
            scoped_out.push((
                "x-erpx-context-assignment".to_owned(),
                context.assignment().to_owned(),
            ));
            scoped_out.push((
                "x-erpx-context-revision".to_owned(),
                context.revision().to_string(),
            ));
            scoped_out.push((
                "x-erpx-context-assignment-version".to_owned(),
                context.assignment_version().to_string(),
            ));
            if !holding_scoped {
                if let Some(branch) = context.branch() {
                    scoped_out.push(("x-erpx-workspace-branch".to_owned(), branch.to_owned()));
                }
                if let Some(department) = context.department() {
                    scoped_out.push((
                        "x-erpx-workspace-department".to_owned(),
                        department.to_owned(),
                    ));
                }
            }
        }
        if !scoped_out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            scoped_out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        scoped_out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, url: &str, holding_scoped: bool) -> Result<TransportResponse, ItError> {
        if holding_scoped && self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(url, &self.send_headers(holding_scoped))
            .map_err(ItError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> ReadinessPort for HttpReadinessPort<T> {
    fn scope_stamp(&self) -> String {
        HttpReadinessPort::scope_stamp(self)
    }

    fn readiness<'a>(&'a self) -> Fut<'a, Readiness> {
        Box::pin(async move {
            let reply = self.get(&self.url("/business-readiness"), true)?;
            let data = readiness_data_of(&reply.body)?;
            readiness_of(&data)
        })
    }

    fn features<'a>(&'a self) -> Fut<'a, Vec<Feature>> {
        Box::pin(async move {
            let reply = self.get(&self.url("/feature-catalogue"), true)?;
            let data = readiness_data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| ItError::Unavailable("malformed response".into()))?;
            Ok(rows
                .iter()
                .map(feature_of)
                .collect::<Option<Vec<Feature>>>()
                .ok_or_else(|| ItError::Unavailable("malformed response".into()))?)
        })
    }

    fn set_rollout<'a>(
        &'a self,
        feature: &'a Feature,
        state: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RolloutReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(ItError::Invalid("holding slug is required".into()));
            }
            if !is_pilot(&feature.id) {
                return Err(ItError::Invalid("pilot feature is required".into()));
            }
            if !feature.permitted {
                return Err(ItError::Invalid(
                    "rollout change is not permitted for this access".into(),
                ));
            }
            if !matches!(state, "off" | "pilot") {
                return Err(ItError::Invalid("rollout state is invalid".into()));
            }
            if !rollout_ok(reason) {
                return Err(ItError::Invalid(
                    "reason must be at least three characters".into(),
                ));
            }
            if feature.version < 0 || !valid_command_key(key) {
                return Err(ItError::Invalid("rollout version or key is invalid".into()));
            }
            let body = serde_json::json!({
                "moduleId": feature.id,
                "state": state,
                "expectedVersion": feature.version,
                "reason": reason.trim(),
            })
            .to_string();
            let mut headers = self.send_headers(true);
            headers.push(("content-type".to_owned(), "application/json".to_owned()));
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
            if let Some(origin) = &self.origin {
                headers.push(("origin".to_owned(), origin.clone()));
            }
            let reply = self
                .transport
                .post(&self.url("/feature-catalogue"), &headers, &body)
                .map_err(|message| {
                    ItError::Uncertain(format!(
                        "rollout result is uncertain: {message}; reload pilot features before trying again"
                    ))
                })?;
            if !(200..300).contains(&reply.status) {
                return Err(map_status(reply.status, &reply.body));
            }
            let data = readiness_data_of(&reply.body).map_err(|_| {
                ItError::Uncertain(
                    "rollout receipt could not be read; reload pilot features before trying again"
                        .into(),
                )
            })?;
            let receipt = RolloutReceipt {
                id: text_of(&data, &["id"]),
                state: text_of(&data, &["state"]),
                version: num_of(&data, &["version"]),
            };
            if receipt.id != feature.id
                || receipt.state != state
                || receipt.version != feature.version + 1
            {
                return Err(ItError::Uncertain(
                    "rollout receipt did not confirm the change; reload pilot features before trying again".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn platform_health<'a>(&'a self) -> Fut<'a, PlatformHealth> {
        Box::pin(async move {
            let base = self
                .platform_base
                .clone()
                .unwrap_or_else(|| self.base.clone());
            let url = format!("{base}/api/v1/platform/operations");
            let reply = self.get(&url, false)?;
            let data = readiness_data_of(&reply.body)?;
            health_of(&data)
        })
    }
}

pub struct HttpItPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    origin: Option<String>,
    transport: T,
}

struct SharedTransport<'a, T: Transport> {
    inner: &'a HttpItPort<T>,
}

impl<'a, T: Transport> SharedTransport<'a, T> {
    fn forwarded(&self, headers: &[(String, String)], mutate: bool) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = headers
            .iter()
            .filter(|(name, _)| !name.eq_ignore_ascii_case("origin"))
            .cloned()
            .collect();
        if mutate {
            if let Some(origin) = &self.inner.origin {
                out.push(("origin".to_owned(), origin.clone()));
            }
        }
        out
    }
}

impl<T: Transport> Transport for SharedTransport<'_, T> {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        let headers = self.forwarded(headers, false);
        self.inner.transport.get(url, &headers)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        let headers = self.forwarded(headers, true);
        self.inner.transport.post(url, &headers, body)
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        let headers = self.forwarded(headers, true);
        self.inner.transport.patch(url, &headers, body)
    }
}

impl<T: Transport> HttpItPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        let headers = headers
            .into_iter()
            .filter(|(name, _)| {
                !CTX_HEADERS
                    .iter()
                    .chain(SERVER_ONLY_HEADERS.iter())
                    .chain(IDENTITY_HEADERS.iter())
                    .chain(STALE_RECORD_HEADERS.iter())
                    .any(|seen| seen.eq_ignore_ascii_case(name))
                    && !name.eq_ignore_ascii_case("origin")
            })
            .collect();
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            origin: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_origin(mut self, origin: impl Into<String>) -> Self {
        self.origin = Some(origin.into());
        self
    }

    pub fn scope_stamp(&self) -> String {
        let base = match &self.context {
            Some(_) => format!(
                "{}\u{1f}{}",
                self.slug,
                ContextIdentity::stamp_of(&self.context)
            ),
            None => self.slug.clone(),
        };
        ContextIdentity::stamp_with_selector(&base, &self.send_headers())
    }

    fn company(&self) -> Option<String> {
        self.context
            .as_ref()
            .map(|context| context.company().to_owned())
    }

    fn ai_adapter<'a>(&'a self) -> HttpAiAdminPort<SharedTransport<'a, T>> {
        let port = HttpAiAdminPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
            SharedTransport { inner: self },
        );
        match &self.context {
            Some(context) => port.with_context(context.clone()),
            None => port,
        }
    }

    fn notification_adapter<'a>(&'a self) -> HttpNotificationsPort<SharedTransport<'a, T>> {
        let port = HttpNotificationsPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
            SharedTransport { inner: self },
        );
        match &self.context {
            Some(context) => port.with_context(context.clone()),
            None => port,
        }
    }

    fn executive_adapter<'a>(&'a self) -> HttpExecutivePort<SharedTransport<'a, T>> {
        let port = HttpExecutivePort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
            SharedTransport { inner: self },
        );
        match &self.context {
            Some(context) => port.with_context(context.clone()),
            None => port,
        }
    }

    fn readiness_adapter<'a>(&'a self) -> HttpReadinessPort<SharedTransport<'a, T>> {
        let port = HttpReadinessPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
            SharedTransport { inner: self },
        );
        let port = match &self.origin {
            Some(origin) => port.with_origin(origin.clone()),
            None => port,
        };
        match &self.context {
            Some(context) => port.with_context(context.clone()),
            None => port,
        }
    }

    fn directory_adapter<'a>(&'a self) -> HttpDirectoryPort<SharedTransport<'a, T>> {
        let port = HttpDirectoryPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
            SharedTransport { inner: self },
        );
        let port = match &self.origin {
            Some(origin) => port.with_origin(origin.clone()),
            None => port,
        };
        match &self.context {
            Some(context) => port.with_context(context.clone()),
            None => port,
        }
    }

    fn gpo_adapter<'a>(&'a self) -> HttpGpoPort<SharedTransport<'a, T>> {
        let port = HttpGpoPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
            SharedTransport { inner: self },
        );
        let port = match &self.origin {
            Some(origin) => port.with_origin(origin.clone()),
            None => port,
        };
        match &self.context {
            Some(context) => port.with_context(context.clone()),
            None => port,
        }
    }

    fn resources_adapter<'a>(&'a self) -> HttpResourcesPort<SharedTransport<'a, T>> {
        let port = HttpResourcesPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
            SharedTransport { inner: self },
        );
        match &self.context {
            Some(context) => port.with_context(context.clone()),
            None => port,
        }
    }

    fn settings_adapter<'a>(&'a self) -> HttpSettingsPort<SharedTransport<'a, T>> {
        let port = HttpSettingsPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
            SharedTransport { inner: self },
        );
        match &self.context {
            Some(context) => port.with_context(context.clone()),
            None => port,
        }
    }

    fn usage_adapter<'a>(&'a self) -> HttpUsagePort<SharedTransport<'a, T>> {
        let port = HttpUsagePort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
            SharedTransport { inner: self },
        );
        match &self.context {
            Some(context) => port.with_context(context.clone()),
            None => port,
        }
    }

    fn approval_adapter<'a>(&'a self) -> HttpApprovalPort<SharedTransport<'a, T>> {
        let port = HttpApprovalPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
            SharedTransport { inner: self },
        );
        match &self.context {
            Some(context) => port.with_context(context.clone()),
            None => port,
        }
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        scoped_headers(&self.headers, self.context.as_ref(), None)
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(ItError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_approval(&self, suffix: &str) -> Result<TransportResponse, ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(ItError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        if reply.status == 404
            && error_code(&reply.body).is_none()
            && error_message(&reply.body).is_none()
        {
            return Err(ItError::Unavailable(
                "approval route is not available through the gateway; reload when the gateway route is active"
                    .into(),
            ));
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, ItError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(ItError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.extend(
            extra
                .iter()
                .filter(|(name, _)| {
                    !STALE_RECORD_HEADERS
                        .iter()
                        .any(|seen| seen.eq_ignore_ascii_case(name))
                        && !name.eq_ignore_ascii_case("origin")
                })
                .cloned(),
        );
        if let Some(origin) = &self.origin {
            headers.push(("origin".to_owned(), origin.clone()));
        }
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(ItError::Uncertain)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        if reply.status >= 500 {
            return Err(ItError::Uncertain(
                "request result could not be read; reload current state before trying again"
                    .into(),
            ));
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn check_record(&self, id: &str, missing: &str) -> Result<(), ItError> {
        if id.is_empty() {
            return Err(ItError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn assignment_rows(&self, data: &Value, key: &str) -> Result<Vec<Assignment>, ItError> {
        let items = strict_rows(&rows_req(data, key)?, "assignment", assignment_of)?;
        if let Some(context) = &self.context {
            for item in &items {
                if !item.company_id.is_empty() && item.company_id != context.company() {
                    return Err(malformed("assignment"));
                }
            }
        }
        Ok(items)
    }
}

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn num_of(row: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
        .unwrap_or(0)
}

fn req_text_of(row: &Value, keys: &[&str]) -> Option<String> {
    let value = text_of(row, keys);
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

fn req_num_of(row: &Value, keys: &[&str], min: i64) -> Option<i64> {
    opt_num_of(row, keys).filter(|value| (min..=1_000_000_000).contains(value))
}

fn bool_of(row: &Value, keys: &[&str]) -> bool {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_bool))
        .unwrap_or(false)
}

fn opt_bool_of(row: &Value, keys: &[&str]) -> Option<bool> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_bool))
}

fn id_of(row: &Value) -> Option<String> {
    let id = row.get("id")?.as_str()?.to_owned();
    if id.is_empty() { None } else { Some(id) }
}

fn entry_of(row: &Value) -> Option<Entry> {
    let id = id_of(row)?;
    let label = {
        let found = text_of(row, &["label"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Entry {
        id,
        kind: text_of(row, &["kind"]),
        label,
        email: text_of(row, &["email"]),
        user_id: text_of(row, &["userId", "user_id"]),
        person_id: text_of(row, &["personId", "person_id"]),
        connection_id: text_of(row, &["connectionId", "connection_id"]),
        external_id: text_of(row, &["externalId", "external_id"]),
        source: text_of(row, &["source"]),
        status: text_of(row, &["status", "state"]),
        account: text_of(row, &["account"]),
        sync: text_of(row, &["sync"]),
        access_status: text_of(row, &["accessStatus", "access_status"]),
    })
}

fn assignment_of(row: &Value) -> Option<Assignment> {
    let id = id_of(row)?;
    Some(Assignment {
        id,
        user_id: text_of(row, &["user_id", "userId"]),
        role: req_text_of(row, &["role"])?,
        scope_kind: text_of(row, &["scope_kind", "scopeKind"]),
        source: text_of(row, &["source"]),
        version: req_num_of(row, &["version"], 0)?,
        active: bool_of(row, &["active"]),
        company_id: text_of(row, &["company_id", "companyId"]),
        branch_id: opt_text_of(row, &["branch_id", "branchId"]),
        scope_node_id: opt_text_of(row, &["scope_node_id", "scopeNodeId"]),
        valid_from: num_of(row, &["valid_from", "validFrom"]),
        valid_until: num_of(row, &["valid_until", "validUntil"]),
        revoked_at: opt_num_of(row, &["revoked_at", "revokedAt"]),
        person_id: opt_text_of(row, &["person_id", "personId"]),
        connection_id: opt_text_of(row, &["connection_id", "connectionId"]),
        identity_status: opt_text_of(row, &["identity_status", "identityStatus"]),
        login_policy: opt_text_of(row, &["login_policy", "loginPolicy"]),
        group_name: opt_text_of(row, &["group_name", "groupName"]),
        connection_status: opt_text_of(row, &["connection_status", "connectionStatus"]),
        directory_enabled: opt_bool_of(row, &["directory_enabled", "directoryEnabled"]),
    })
}

fn data_of(body: &str) -> Result<Value, ItError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| ItError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| ItError::Unavailable("missing data envelope".into()))
}

fn readiness_data_of(body: &str) -> Result<Value, ItError> {
    data_of(body).map_err(|_| ItError::Unavailable("malformed response".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

pub fn revoke_reason_ok(reason: &str) -> bool {
    let reason = reason.trim();
    (3..=1000).contains(&reason.encode_utf16().count()) && !reason.chars().any(char::is_control)
}

pub fn revoke_key(assignment: &Assignment, reason: &str) -> String {
    let version = assignment.version.to_string();
    command_key("it-revoke", &[&assignment.id, &version, reason.trim()])
}

pub fn agent_revoke_key(assign: &AgentAssign, reason: &str) -> String {
    let version = assign.version.to_string();
    command_key("it-agent-revoke", &[&assign.id, &version, reason.trim()])
}

pub fn agent_revoke_body(assign: &AgentAssign, reason: &str) -> String {
    serde_json::json!({
        "id": assign.id,
        "entity": "assignment",
        "action": "revoke",
        "expectedVersion": assign.version,
        "reason": reason.trim(),
    })
    .to_string()
}

pub fn access_preview_key(body: &str) -> String {
    command_key("it-access-preview", &[body])
}

const PROTECTED_PERMISSIONS: [&str; 2] = ["company.owner", "iam.recovery"];
pub const SCOPE_KINDS: [&str; 3] = ["holding", "branch", "department"];

pub fn people_text_ok(value: &str, min: usize, max: usize) -> bool {
    let value = value.trim();
    (min..=max).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

pub fn valid_preview_token(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

fn role_receipt_ok(change: Option<&Value>, id: &str) -> bool {
    let Some(change) = change.filter(|change| change.is_object()) else {
        return false;
    };
    let text_ok = |key: &str, min: usize, max: usize| {
        change.get(key).and_then(Value::as_str).is_some_and(|value| {
            value.trim() == value && people_text_ok(value, min, max)
        })
    };
    if !text_ok("name", 2, 100) || !text_ok("reason", 3, 1000) {
        return false;
    }
    let Some(expected) = change
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 0)
    else {
        return false;
    };
    let permissions_ok = change
        .get("permissions")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            !items.is_empty()
                && items.len() <= 1000
                && items.iter().all(|item| {
                    item.as_str().is_some_and(|permission| {
                        permission.trim() == permission
                            && (1..=180).contains(&permission.chars().count())
                            && !permission.chars().any(char::is_control)
                            && !PROTECTED_PERMISSIONS.contains(&permission)
                    })
                })
        });
    let scopes_ok = change
        .get("scopes")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            !items.is_empty()
                && items.len() <= 3
                && items.iter().all(|item| {
                    item.as_str()
                        .is_some_and(|scope| SCOPE_KINDS.contains(&scope))
                })
        });
    if !permissions_ok || !scopes_ok {
        return false;
    }
    match change.get("id") {
        Some(Value::String(change_id)) => {
            change_id.as_str() == id && change_id.starts_with("custom_")
        }
        Some(Value::Null) | None => expected == 0 && id.starts_with("custom_"),
        _ => false,
    }
}

pub fn permission_available(snapshot: &AccessSnapshot, id: &str) -> bool {
    !PROTECTED_PERMISSIONS.contains(&id) && snapshot.permissions.iter().any(|held| held.id == id)
}

pub fn role_delegable(snapshot: &AccessSnapshot, role: &AccessRole) -> bool {
    (!role.permissions.is_empty() || !role.grantable_permissions.is_empty())
        && role
            .permissions
            .iter()
            .chain(role.grantable_permissions.iter())
            .all(|permission| permission_available(snapshot, permission))
}

pub fn access_apply_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("it-access-{nonce}");
    if valid_command_key(&key) {
        Some(key)
    } else {
        None
    }
}

pub fn role_editable(role: &AccessRole) -> bool {
    !role.built_in && role.id.starts_with("custom_") && role.revision >= 0
}

fn role_change(
    snapshot: &AccessSnapshot,
    id: Option<&str>,
    expected_version: i64,
    name: &str,
    permissions: &[String],
    scopes: &[String],
    reason: &str,
) -> Option<Value> {
    if !snapshot.can_apply {
        return None;
    }
    let name = name.trim();
    let reason = reason.trim();
    if !people_text_ok(name, 2, 100) || !people_text_ok(reason, 3, 1000) {
        return None;
    }
    if permissions.is_empty() || permissions.len() > 1000 {
        return None;
    }
    let mut picked: Vec<String> = Vec::new();
    for permission in permissions {
        if !permission_available(snapshot, permission) {
            return None;
        }
        if !picked.contains(permission) {
            picked.push(permission.clone());
        }
    }
    if scopes.is_empty()
        || scopes.len() > 3
        || scopes
            .iter()
            .any(|scope| !SCOPE_KINDS.contains(&scope.as_str()))
    {
        return None;
    }
    let picked_scopes: Vec<Value> = SCOPE_KINDS
        .iter()
        .filter(|kind| scopes.iter().any(|scope| scope == *kind))
        .map(|kind| Value::String((*kind).to_owned()))
        .collect();
    let mut change = serde_json::json!({
        "operation": "role",
        "expectedVersion": expected_version,
        "name": name,
        "permissions": picked,
        "scopes": picked_scopes,
        "reason": reason,
    });
    if let Some(id) = id {
        change["id"] = Value::String(id.to_owned());
    }
    Some(change)
}

pub fn new_role_change(
    snapshot: &AccessSnapshot,
    name: &str,
    permissions: &[String],
    scopes: &[String],
    reason: &str,
) -> Option<Value> {
    role_change(snapshot, None, 0, name, permissions, scopes, reason)
}

pub fn new_role_edit_change(
    snapshot: &AccessSnapshot,
    role_id: &str,
    name: &str,
    permissions: &[String],
    scopes: &[String],
    reason: &str,
) -> Option<Value> {
    let role = snapshot.roles.iter().find(|row| row.id == role_id)?;
    if !role_editable(role) {
        return None;
    }
    role_change(
        snapshot,
        Some(role_id),
        role.revision,
        name,
        permissions,
        scopes,
        reason,
    )
}

fn subject_access_change(
    snapshot: &AccessSnapshot,
    operation: &str,
    subject_id: &str,
    role_id: &str,
    scope_kind: &str,
    scope_node_id: Option<&str>,
    valid_until: i64,
    reason: &str,
) -> Option<Value> {
    if !snapshot.can_apply || snapshot.authorizing_until <= 0 {
        return None;
    }
    let reason = reason.trim();
    if !people_text_ok(reason, 3, 1000) {
        return None;
    }
    if !SCOPE_KINDS.contains(&scope_kind) {
        return None;
    }
    let subject = snapshot.subjects.iter().find(|row| row.id == subject_id)?;
    let account_ready = if operation == "invite" {
        !subject.has_user && !subject.email.trim().is_empty()
    } else {
        subject.has_user
    };
    if !account_ready || subject.status == "suspended" {
        return None;
    }
    if subject.kind == "internal" && subject.status != "active" {
        return None;
    }
    let role = snapshot.roles.iter().find(|row| row.id == role_id)?;
    if !role_delegable(snapshot, role) || !role.scopes.iter().any(|scope| scope == scope_kind) {
        return None;
    }
    let node: Option<String> = if scope_kind == "holding" {
        if scope_node_id.is_some() {
            return None;
        }
        None
    } else {
        let node_id = scope_node_id?;
        if !snapshot
            .units
            .iter()
            .any(|unit| unit.kind == scope_kind && unit.id == node_id)
        {
            return None;
        }
        Some(node_id.to_owned())
    };
    if valid_until <= 0 || valid_until > snapshot.authorizing_until {
        return None;
    }
    Some(serde_json::json!({
        "operation": operation,
        "subjectId": subject_id,
        "roleId": role_id,
        "scopeKind": scope_kind,
        "scopeNodeId": node,
        "validUntil": valid_until,
        "reason": reason,
    }))
}

pub fn new_grant_change(
    snapshot: &AccessSnapshot,
    subject_id: &str,
    role_id: &str,
    scope_kind: &str,
    scope_node_id: Option<&str>,
    valid_until: i64,
    reason: &str,
) -> Option<Value> {
    subject_access_change(
        snapshot,
        "grant",
        subject_id,
        role_id,
        scope_kind,
        scope_node_id,
        valid_until,
        reason,
    )
}

pub fn new_invite_change(
    snapshot: &AccessSnapshot,
    subject_id: &str,
    role_id: &str,
    scope_kind: &str,
    scope_node_id: Option<&str>,
    valid_until: i64,
    reason: &str,
) -> Option<Value> {
    subject_access_change(
        snapshot,
        "invite",
        subject_id,
        role_id,
        scope_kind,
        scope_node_id,
        valid_until,
        reason,
    )
}

pub fn account_email_ok(value: &str) -> bool {
    let value = value.trim();
    if value.len() > 254 || !people_text_ok(value, 3, 254) {
        return false;
    }
    if value.chars().any(char::is_whitespace) {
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
}

pub fn new_account_change(
    snapshot: &AccessSnapshot,
    name: &str,
    email: &str,
    reason: &str,
) -> Option<Value> {
    if !snapshot.can_apply {
        return None;
    }
    let name = name.trim();
    let email = email.trim();
    let reason = reason.trim();
    if !people_text_ok(name, 2, 150) || !account_email_ok(email) {
        return None;
    }
    if !people_text_ok(reason, 3, 1000) {
        return None;
    }
    Some(serde_json::json!({
        "operation": "account",
        "name": name,
        "email": email,
        "reason": reason,
    }))
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146096
    } / 146097;
    let doe = shifted - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn month_days(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

pub fn parse_local_millis(text: &str) -> Option<i64> {
    let (date, time) = text.trim().split_once('T')?;
    let mut dates = date.split('-');
    let year: i64 = dates.next()?.parse().ok()?;
    let month: i64 = dates.next()?.parse().ok()?;
    let day: i64 = dates.next()?.parse().ok()?;
    if dates.next().is_some() || !(1..=9999).contains(&year) {
        return None;
    }
    if !(1..=12).contains(&month) || day < 1 || day > month_days(year, month) {
        return None;
    }
    let mut times = time.split(':');
    let hour: i64 = times.next()?.parse().ok()?;
    let minute: i64 = times.next()?.parse().ok()?;
    let second: i64 = match times.next() {
        Some(part) => part.parse().ok()?,
        None => 0,
    };
    if times.next().is_some()
        || !(0..24).contains(&hour)
        || !(0..60).contains(&minute)
        || !(0..60).contains(&second)
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000)
}

pub fn format_millis(millis: i64) -> String {
    let days = millis.div_euclid(86_400_000);
    let within = millis.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let hour = within / 3_600_000;
    let minute = (within % 3_600_000) / 60_000;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

fn str_list_of(row: &Value, key: &str) -> Option<Vec<String>> {
    match row.get(key) {
        None => Some(Vec::new()),
        Some(value) => value.as_array().and_then(|items| {
            items
                .iter()
                .map(|item| item.as_str().map(str::to_owned))
                .collect::<Option<Vec<String>>>()
        }),
    }
}

fn opt_num_of(row: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
}

fn agent_title(row: &Value, id: &str, keys: &[&str]) -> String {
    let found = text_of(row, keys);
    if found.is_empty() {
        id.to_owned()
    } else {
        found
    }
}

fn catalog_of(row: &Value) -> Option<AgentCatalog> {
    let id = id_of(row)?;
    Some(AgentCatalog {
        name: agent_title(row, &id, &["name", "label"]),
        status: req_text_of(row, &["status", "effective_status", "effectiveStatus"])?,
        version: req_num_of(row, &["version"], 0)?,
        created_at: num_of(row, &["created_at", "createdAt"]),
        updated_at: num_of(row, &["updated_at", "updatedAt"]),
        id,
    })
}

fn agent_version_of(row: &Value) -> Option<AgentVersion> {
    let id = id_of(row)?;
    Some(AgentVersion {
        agent_id: text_of(row, &["agent_id", "agentId"]),
        agent_name: agent_title(row, &id, &["agent_name", "agentName", "name", "label"]),
        version_number: num_of(row, &["version_number", "versionNumber"]),
        status: text_of(row, &["status"]),
        version: num_of(row, &["version"]),
        created_at: num_of(row, &["created_at", "createdAt"]),
        updated_at: num_of(row, &["updated_at", "updatedAt"]),
        id,
    })
}

fn agent_pool_of(row: &Value, members: &[String]) -> Option<AgentPool> {
    let id = id_of(row)?;
    Some(AgentPool {
        name: agent_title(row, &id, &["name", "label"]),
        status: text_of(row, &["status", "effective_status", "effectiveStatus"]),
        version: num_of(row, &["version"]),
        members: members.to_vec(),
        created_at: num_of(row, &["created_at", "createdAt"]),
        updated_at: num_of(row, &["updated_at", "updatedAt"]),
        id,
    })
}

fn agent_assign_of(row: &Value) -> Option<AgentAssign> {
    let id = id_of(row)?;
    Some(AgentAssign {
        agent_version_id: text_of(row, &["agent_version_id", "agentVersionId"]),
        version_number: num_of(row, &["version_number", "versionNumber"]),
        agent_name: agent_title(row, &id, &["agent_name", "agentName", "name", "label"]),
        pool_id: text_of(row, &["pool_id", "poolId"]),
        user_id: text_of(row, &["user_id", "userId"]),
        scope_path: text_of(row, &["scope_path", "scopePath"]),
        status: req_text_of(row, &["status"])?,
        effective_status: text_of(row, &["effective_status", "effectiveStatus", "status"]),
        version: req_num_of(row, &["version"], 0)?,
        created_at: num_of(row, &["created_at", "createdAt"]),
        updated_at: num_of(row, &["updated_at", "updatedAt"]),
        id,
    })
}

fn agent_invocation_of(row: &Value) -> Option<AgentInvocation> {
    let id = id_of(row)?;
    Some(AgentInvocation {
        session_id: text_of(row, &["session_id", "sessionId"]),
        turn_id: text_of(row, &["turn_id", "turnId", "name"]),
        user_id: text_of(row, &["user_id", "userId"]),
        agent_version_id: text_of(row, &["agent_version_id", "agentVersionId"]),
        outcome: text_of(row, &["outcome", "status"]),
        input_tokens: opt_num_of(row, &["input_tokens", "inputTokens"]),
        output_tokens: opt_num_of(row, &["output_tokens", "outputTokens"]),
        created_at: num_of(row, &["created_at", "createdAt"]),
        id,
    })
}

fn agent_session_of(row: &Value) -> Option<AgentSession> {
    let id = id_of(row)?;
    Some(AgentSession {
        user_id: text_of(row, &["user_id", "userId"]),
        assignment_id: text_of(row, &["assignment_id", "assignmentId"]),
        agent_assignment_id: text_of(row, &["agent_assignment_id", "agentAssignmentId"]),
        conversation_key: text_of(row, &["conversation_key", "conversationKey", "name"]),
        generation: num_of(row, &["generation"]),
        status: text_of(row, &["status"]),
        effective_status: text_of(row, &["effective_status", "effectiveStatus", "status"]),
        expires_at: num_of(row, &["expires_at", "expiresAt"]),
        last_used_at: num_of(row, &["last_used_at", "lastUsedAt"]),
        created_at: num_of(row, &["created_at", "createdAt"]),
        updated_at: num_of(row, &["updated_at", "updatedAt"]),
        id,
    })
}

fn agent_page_of(data: &Value) -> Result<AgentPage, ItError> {
    let mut members: Vec<(String, String)> = Vec::new();
    for row in rows_req(data, "members")? {
        if row.get("revoked_at").is_some_and(|value| !value.is_null()) {
            continue;
        }
        let pool_id = text_of(row, &["pool_id", "poolId"]);
        let user_id = text_of(row, &["user_id", "userId"]);
        if pool_id.is_empty() || user_id.is_empty() {
            return Err(malformed("member"));
        }
        members.push((pool_id, user_id));
    }
    let mut pools = Vec::new();
    for row in rows_req(data, "pools")? {
        let id = id_of(row).ok_or_else(|| malformed("pool"))?;
        let own: Vec<String> = members
            .iter()
            .filter(|(pool_id, _)| pool_id == &id)
            .map(|(_, user_id)| user_id.clone())
            .collect();
        pools.push(agent_pool_of(row, &own).ok_or_else(|| malformed("pool"))?);
    }
    Ok(AgentPage {
        catalog: strict_rows(&rows_req(data, "agents")?, "agent", catalog_of)?,
        versions: strict_rows(&rows_req(data, "versions")?, "agent version", agent_version_of)?,
        pools,
        assignments: strict_rows(
            &rows_req(data, "assignments")?,
            "agent assignment",
            agent_assign_of,
        )?,
        invocations: strict_rows(
            &rows_req(data, "invocations")?,
            "agent invocation",
            agent_invocation_of,
        )?,
        sessions: strict_rows(&rows_req(data, "sessions")?, "agent session", agent_session_of)?,
    })
}

fn agent_detail_of(
    kind: AgentKind,
    page: &AgentPage,
    id: &str,
) -> Result<Option<AgentDetail>, ItError> {
    match kind {
        AgentKind::Version => {
            let mut matching = page.versions.iter().filter(|row| row.id == id);
            let Some(row) = matching.next() else {
                return Ok(None);
            };
            if matching.next().is_some() {
                return Err(ItError::Unavailable("duplicate agent record".into()));
            }
            Ok(Some(AgentDetail::Version(row.clone())))
        }
        AgentKind::Pool => {
            let mut matching = page.pools.iter().filter(|row| row.id == id);
            let Some(row) = matching.next() else {
                return Ok(None);
            };
            if matching.next().is_some() {
                return Err(ItError::Unavailable("duplicate agent record".into()));
            }
            Ok(Some(AgentDetail::Pool(row.clone())))
        }
        AgentKind::Assignment => {
            let mut matching = page.assignments.iter().filter(|row| row.id == id);
            let Some(row) = matching.next() else {
                return Ok(None);
            };
            if matching.next().is_some() {
                return Err(ItError::Unavailable("duplicate agent record".into()));
            }
            Ok(Some(AgentDetail::Assignment(row.clone())))
        }
        AgentKind::Invocation | AgentKind::Session => Ok(None),
    }
}

fn opt_text_of(row: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn subject_of(row: &Value) -> Option<AccessSubject> {
    let id = id_of(row)?;
    let email = text_of(row, &["email"]);
    let name = {
        let found = text_of(row, &["name", "label"]);
        if found.is_empty() {
            if email.is_empty() {
                id.clone()
            } else {
                email.clone()
            }
        } else {
            found
        }
    };
    Some(AccessSubject {
        id,
        name,
        email,
        kind: text_of(row, &["kind"]),
        status: text_of(row, &["status"]),
        has_user: opt_text_of(row, &["userId", "user_id"]).is_some(),
    })
}

fn access_role_of(row: &Value) -> Option<AccessRole> {
    let id = id_of(row)?;
    let name = {
        let found = text_of(row, &["name", "label"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(AccessRole {
        id,
        name,
        revision: req_num_of(row, &["revision", "version"], 1)?,
        built_in: bool_of(row, &["builtIn", "built_in"]),
        permissions: str_list_of(row, "permissions")?,
        grantable_permissions: str_list_of(row, "grantablePermissions")?,
        scopes: str_list_of(row, "scopes")?,
    })
}

fn unit_of(row: &Value) -> Option<AccessUnit> {
    let id = id_of(row)?;
    let name = {
        let found = text_of(row, &["name", "label"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(AccessUnit {
        id,
        name,
        kind: text_of(row, &["kind"]),
        branch_id: opt_text_of(row, &["branchId", "branch_id"]),
    })
}

fn permission_of(row: &Value) -> Option<AccessPermission> {
    let id = id_of(row)?;
    if PROTECTED_PERMISSIONS.contains(&id.as_str()) {
        return None;
    }
    let label = {
        let found = text_of(row, &["label", "name"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(AccessPermission { id, label })
}

fn malformed(label: &str) -> ItError {
    ItError::Unavailable(format!("malformed {label} row"))
}

fn strict_rows<T>(
    rows: &[&Value],
    label: &str,
    parse: impl Fn(&Value) -> Option<T>,
) -> Result<Vec<T>, ItError> {
    rows.iter()
        .map(|row| parse(row).ok_or_else(|| malformed(label)))
        .collect()
}

fn rows_req<'a>(data: &'a Value, key: &str) -> Result<Vec<&'a Value>, ItError> {
    data.get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .ok_or_else(|| ItError::Unavailable(format!("missing {key} list")))
}

impl<T: Transport + Send + Sync> ItPort for HttpItPort<T> {
    fn list_entries<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        Box::pin(async move {
            let suffix = format!("/people/access/entries{}", cursor_suffix(cursor));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = strict_rows(&rows_req(&data, "items")?, "entry", entry_of)?;
            Ok(EntryPage {
                items,
                total: num_of(&data, &["total"]),
                next_cursor: data
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
    }

    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(ItError::Invalid("entry id is required".into()));
            }
            let suffix = format!("/people/access/objects/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let Some(entry) = entry_of(nested(&data, "entry")) else {
                return Err(ItError::Unavailable("malformed entry record".into()));
            };
            if entry.id != id {
                return Err(ItError::Unavailable("malformed entry record".into()));
            }
            Ok(Some(EntryDetail {
                entry,
                assignments: self.assignment_rows(&data, "assignments")?,
                linked: strict_rows(&rows_req(&data, "linked")?, "entry", entry_of)?,
            }))
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        Box::pin(async move {
            let reply = self.get("/iam/assignments")?;
            let data = data_of(&reply.body)?;
            let items = self.assignment_rows(&data, "assignments")?;
            Ok(AssignmentPage { items })
        })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async move {
            self.check_record(id, "assignment id is required")?;
            let reply = self.get("/iam/assignments")?;
            let data = data_of(&reply.body)?;
            let items = self.assignment_rows(&data, "assignments")?;
            let mut matching = items.iter().filter(|item| item.id == id);
            let Some(row) = matching.next() else {
                return Ok(None);
            };
            if matching.next().is_some() {
                return Err(ItError::Unavailable("duplicate assignment".into()));
            }
            Ok(Some(row.clone()))
        })
    }

    fn revoke_assignment<'a>(
        &'a self,
        assignment: &'a Assignment,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.check_record(&assignment.id, "assignment id is required")?;
            if !(1..=1_000_000_000).contains(&assignment.version) {
                return Err(ItError::Invalid(
                    "assignment version is out of range; reload the assignment".into(),
                ));
            }
            if assignment.revoked_at.is_some() {
                return Err(ItError::Invalid(
                    "assignment is already revoked; reload the assignment".into(),
                ));
            }
            if !revoke_reason_ok(reason) {
                return Err(ItError::Invalid(
                    "reason must be 3 to 1,000 characters without control characters".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(ItError::Invalid("idempotency key is invalid".into()));
            }
            let body = serde_json::json!({
                "expectedVersion": assignment.version,
                "reason": reason.trim(),
            })
            .to_string();
            let suffix = format!("/iam/assignments/{}/revoke", escape(&assignment.id));
            let reply = self.post(
                &suffix,
                &body,
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let data = data_of(&reply.body).map_err(|_| {
                ItError::Uncertain(
                    "revoke result could not be read; reload the assignment before trying again"
                        .into(),
                )
            })?;
            let id_ok = data.get("id").and_then(Value::as_str) == Some(assignment.id.as_str());
            let status_ok = data.get("status").and_then(Value::as_str) == Some("revoked");
            let version_ok =
                data.get("version").and_then(Value::as_i64) == Some(assignment.version + 1);
            if !(id_ok && status_ok && version_ok) {
                return Err(ItError::Uncertain(
                    "revoke receipt did not confirm the change; reload the assignment before trying again"
                        .into(),
                ));
            }
            Ok(())
        })
    }

    fn get_access_snapshot<'a>(&'a self) -> Fut<'a, AccessSnapshot> {
        Box::pin(async move {
            let reply = self.get("/iam/people-access")?;
            let data = data_of(&reply.body)?;
            let subjects = strict_rows(&rows_req(&data, "subjects")?, "subject", subject_of)?;
            let roles = strict_rows(&rows_req(&data, "roles")?, "role", access_role_of)?;
            let units = strict_rows(&rows_req(&data, "units")?, "unit", unit_of)?;
            let mut permissions = Vec::new();
            for row in rows_req(&data, "permissions")? {
                match permission_of(row) {
                    Some(permission) => permissions.push(permission),
                    None => match row.get("id").and_then(Value::as_str) {
                        Some(id) if PROTECTED_PERMISSIONS.contains(&id) => {}
                        _ => return Err(malformed("permission")),
                    },
                }
            }
            Ok(AccessSnapshot {
                subjects,
                roles,
                units,
                permissions,
                can_apply: bool_of(&data, &["canApply", "can_apply"]),
                authorizing_until: num_of(&data, &["authorizingUntil", "authorizing_until"]),
            })
        })
    }

    fn preview_access_change<'a>(&'a self, change: &'a Value) -> Fut<'a, AccessPreview> {
        Box::pin(async move {
            let operation = change.get("operation").and_then(Value::as_str);
            if !change.is_object() || !matches!(operation, Some("role" | "grant" | "invite" | "account")) {
                return Err(ItError::Invalid("reviewed change is invalid".into()));
            }
            let body = serde_json::json!({ "change": change }).to_string();
            let key = access_preview_key(&body);
            let reply = self.post(
                "/iam/people-access/preview",
                &body,
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key),
                ],
            )?;
            let data = data_of(&reply.body).map_err(|_| {
                ItError::Uncertain(
                    "preview result could not be read; reload access setup before trying again"
                        .into(),
                )
            })?;
            let token = data
                .get("token")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if !valid_preview_token(&token) {
                return Err(ItError::Uncertain(
                    "preview receipt did not confirm the change; reload access setup before trying again"
                        .into(),
                ));
            }
            Ok(AccessPreview {
                token,
                summary: text_of(&data, &["summary"]),
                expires_at: num_of(&data, &["expiresAt", "expires_at"]),
            })
        })
    }

    fn apply_access_change<'a>(&'a self, token: &'a str, key: &'a str) -> Fut<'a, AccessReceipt> {
        Box::pin(async move {
            if !valid_preview_token(token) {
                return Err(ItError::Invalid("preview token is invalid".into()));
            }
            if !valid_command_key(key) {
                return Err(ItError::Invalid("idempotency key is invalid".into()));
            }
            let body = serde_json::json!({ "previewToken": token }).to_string();
            let reply = self.post(
                "/iam/people-access/apply",
                &body,
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let data = data_of(&reply.body).map_err(|_| {
                ItError::Uncertain(
                    "apply result could not be read; reload access setup before trying again"
                        .into(),
                )
            })?;
            let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
            let assignment_id = opt_text_of(&data, &["assignmentId", "assignment_id"]);
            let invitation_id = opt_text_of(&data, &["invitationId", "invitation_id"]);
            let change = data.get("change");
            let operation = change
                .and_then(|change| change.get("operation"))
                .and_then(Value::as_str);
            let subject_id = opt_text_of(&data, &["subjectId", "subject_id"]);
            let change_subject = change
                .and_then(|change| change.get("subjectId"))
                .and_then(Value::as_str);
            let change_assignment = change
                .and_then(|change| change.get("assignmentId"))
                .and_then(Value::as_str);
            let confirmed = match operation {
                Some("account") => true,
                Some("role") => role_receipt_ok(change, id),
                Some("grant") => {
                    subject_id.as_deref() == Some(id)
                        && change_subject == Some(id)
                        && assignment_id.is_some()
                }
                Some("invite") => {
                    subject_id.as_deref() == Some(id)
                        && change_subject == Some(id)
                        && assignment_id.is_some()
                        && invitation_id.is_some()
                }
                Some("revoke") => {
                    assignment_id.as_deref() == Some(id) && change_assignment == Some(id)
                }
                _ => false,
            };
            if id.is_empty() || !confirmed {
                return Err(ItError::Uncertain(
                    "apply receipt did not confirm the change; reload access setup before trying again"
                        .into(),
                ));
            }
            Ok(AccessReceipt {
                id: id.to_owned(),
                assignment_id,
                invitation_id,
            })
        })
    }

    fn list_agents<'a>(&'a self) -> Fut<'a, AgentPage> {
        Box::pin(async move {
            let reply = self.get("/agents")?;
            let data = data_of(&reply.body)?;
            agent_page_of(&data)
        })
    }

    fn get_agent_record<'a>(
        &'a self,
        kind: AgentKind,
        id: &'a str,
    ) -> Fut<'a, Option<AgentDetail>> {
        Box::pin(async move {
            if !agent_id_ok(id) {
                return Err(ItError::Invalid("agent record id is required".into()));
            }
            match kind {
                AgentKind::Version | AgentKind::Pool | AgentKind::Assignment => {
                    let page = self.list_agents().await?;
                    agent_detail_of(kind, &page, id)
                }
                AgentKind::Invocation | AgentKind::Session => {
                    let body = serde_json::json!({
                        "kind": "record",
                        "recordKind": kind.segment(),
                        "id": id,
                    })
                    .to_string();
                    let reply = match self.post(
                        "/agent/workspace-read",
                        &body,
                        &[("content-type".to_owned(), "application/json".to_owned())],
                    ) {
                        Ok(reply) => reply,
                        Err(ItError::NotFound) => return Ok(None),
                        Err(ItError::Uncertain(message)) => {
                            return Err(ItError::Unavailable(message));
                        }
                        Err(error) => return Err(error),
                    };
                    let data = data_of(&reply.body)?;
                    let row = nested(&data, "row");
                    let detail = match kind {
                        AgentKind::Invocation => {
                            agent_invocation_of(row).map(AgentDetail::Invocation)
                        }
                        AgentKind::Session => agent_session_of(row).map(AgentDetail::Session),
                        _ => None,
                    };
                    match detail {
                        Some(detail) if detail_id(&detail) == id => Ok(Some(detail)),
                        _ => Err(ItError::Unavailable("malformed agent record".into())),
                    }
                }
            }
        })
    }

    fn revoke_agent_assignment<'a>(
        &'a self,
        assign: &'a AgentAssign,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.check_record(&assign.id, "agent assignment id is required")?;
            if !agent_id_ok(&assign.id) {
                return Err(ItError::Invalid(
                    "agent assignment id is required".into(),
                ));
            }
            if !(1..=1_000_000_000).contains(&assign.version) {
                return Err(ItError::Invalid(
                    "agent assignment version is out of range; reload the assignment".into(),
                ));
            }
            if !revoke_reason_ok(reason) {
                return Err(ItError::Invalid(
                    "reason must be 3 to 1,000 characters without control characters".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(ItError::Invalid("idempotency key is invalid".into()));
            }
            let body = agent_revoke_body(assign, reason);
            let reply = self.post(
                "/agents",
                &body,
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let data = data_of(&reply.body).map_err(|_| {
                ItError::Uncertain(
                    "agent revoke result could not be read; reload the agent assignment before trying again"
                        .into(),
                )
            })?;
            let id_ok = data.get("id").and_then(Value::as_str) == Some(assign.id.as_str());
            let status_ok =
                data.get("status").and_then(Value::as_str) == Some("revoked");
            let version_ok =
                data.get("version").and_then(Value::as_i64) == Some(assign.version + 1);
            if !(id_ok && status_ok && version_ok) {
                return Err(ItError::Uncertain(
                    "agent revoke receipt did not confirm the change; reload the agent assignment before trying again"
                        .into(),
                ));
            }
            Ok(())
        })
    }

    fn list_approvals<'a>(&'a self) -> Fut<'a, ApprovalQueue> {
        Box::pin(async move {
            let reply = self.get_approval("/workflow/approvals")?;
            parse_queue(&reply.body, self.company().as_deref())
        })
    }

    fn get_approval_evidence<'a>(
        &'a self,
        kind: &'a str,
        record_id: &'a str,
    ) -> Fut<'a, ApprovalEvidence> {
        Box::pin(async move {
            if !evidence_query_ok(kind, record_id) {
                return Err(ItError::Invalid(
                    "approval kind or record is invalid".into(),
                ));
            }
            let suffix = format!(
                "/workflow/approvals/{}/{}/evidence",
                escape(kind),
                escape(record_id)
            );
            let reply = self.get_approval(&suffix)?;
            parse_evidence(&reply.body, kind, record_id, self.company().as_deref())
        })
    }

    fn reroute_approval<'a>(
        &'a self,
        input: &'a RerouteInput,
        key: &'a str,
    ) -> Fut<'a, RerouteReceipt> {
        Box::pin(async move {
            let port = self.approval_adapter();
            port.reroute_approval(input, key).await
        })
    }

    fn approval_scope_stamp(&self) -> String {
        self.scope_stamp()
    }

    fn ai_overview<'a>(&'a self) -> Fut<'a, AiOverview> {
        Box::pin(async move {
            let port = self.ai_adapter();
            port.load().await
        })
    }

    fn ai_discover<'a>(&'a self, input: &'a AiDiscoveryInput) -> Fut<'a, AiDiscovery> {
        Box::pin(async move {
            let port = self.ai_adapter();
            port.discover(input).await
        })
    }

    fn ai_save<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a AiConnectionInput,
        key: &'a str,
    ) -> Fut<'a, AiSaveReceipt> {
        Box::pin(async move {
            let port = self.ai_adapter();
            port.save(id, input, key).await
        })
    }

    fn ai_test<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, AiTestReceipt> {
        Box::pin(async move {
            let port = self.ai_adapter();
            port.test(id, expected_version, key).await
        })
    }

    fn ai_activate<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, AiVersionReceipt> {
        Box::pin(async move {
            let port = self.ai_adapter();
            port.activate(id, expected_version, key).await
        })
    }

    fn ai_set_disabled<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        disable_uses: bool,
        remove: bool,
        key: &'a str,
    ) -> Fut<'a, AiVersionReceipt> {
        Box::pin(async move {
            let port = self.ai_adapter();
            port.set_disabled(id, expected_version, disable_uses, remove, key)
                .await
        })
    }

    fn ai_select<'a>(&'a self, input: &'a AiSelectionInput, key: &'a str) -> Fut<'a, i64> {
        Box::pin(async move {
            let port = self.ai_adapter();
            port.select(input, key).await
        })
    }

    fn get_notification_settings<'a>(&'a self) -> Fut<'a, PushSettings> {
        Box::pin(async move {
            let port = self.notification_adapter();
            port.get_settings().await
        })
    }

    fn save_notification_preferences<'a>(
        &'a self,
        input: &'a PushPreferenceInput,
        key: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let port = self.notification_adapter();
            port.save_preferences(input, key).await
        })
    }

    fn notification_scope_stamp(&self) -> String {
        self.scope_stamp()
    }

    fn list_executive_reports<'a>(&'a self) -> Fut<'a, ExecutiveLibrary> {
        Box::pin(async move {
            let port = self.executive_adapter();
            port.library().await
        })
    }

    fn get_executive_report<'a>(&'a self, report_id: &'a str) -> Fut<'a, ReportView> {
        Box::pin(async move {
            let port = self.executive_adapter();
            port.view(report_id).await
        })
    }

    fn get_executive_data<'a>(&'a self, report_id: &'a str) -> Fut<'a, ReportData> {
        Box::pin(async move {
            let port = self.executive_adapter();
            port.data(report_id).await
        })
    }

    fn search_executive_recipients<'a>(
        &'a self,
        report_id: &'a str,
        query: &'a str,
    ) -> Fut<'a, Vec<Recipient>> {
        Box::pin(async move {
            let port = self.executive_adapter();
            port.recipients(report_id, query).await
        })
    }

    fn get_executive_preview_contexts<'a>(
        &'a self,
        report_id: &'a str,
        recipient_id: &'a str,
    ) -> Fut<'a, Vec<PreviewContextChoice>> {
        Box::pin(async move {
            let port = self.executive_adapter();
            port.preview_contexts(report_id, recipient_id).await
        })
    }

    fn create_executive_report<'a>(&'a self, title: &'a str, key: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            let port = self.executive_adapter();
            port.create(title, key).await
        })
    }

    fn preview_executive_share<'a>(&'a self, request: &'a ShareRequest) -> Fut<'a, SharePreview> {
        Box::pin(async move {
            let port = self.executive_adapter();
            port.preview(request).await
        })
    }

    fn share_executive_report<'a>(
        &'a self,
        request: &'a ShareRequest,
        key: &'a str,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            let port = self.executive_adapter();
            port.share(request, key).await
        })
    }

    fn revoke_executive_share<'a>(
        &'a self,
        report_id: &'a str,
        share_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            let port = self.executive_adapter();
            port.revoke_share(report_id, share_id, key).await
        })
    }

    fn save_executive_report<'a>(
        &'a self,
        request: &'a SaveRequest,
        key: &'a str,
    ) -> Fut<'a, i64> {
        Box::pin(async move {
            let port = self.executive_adapter();
            port.save(request, key).await
        })
    }

    fn restore_executive_report<'a>(
        &'a self,
        report_id: &'a str,
        version: i64,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, i64> {
        Box::pin(async move {
            let port = self.executive_adapter();
            port.restore(report_id, version, expected_version, key)
                .await
        })
    }

    fn executive_scope_stamp(&self) -> String {
        self.scope_stamp()
    }

    fn get_readiness<'a>(&'a self) -> Fut<'a, Readiness> {
        Box::pin(async move {
            let port = self.readiness_adapter();
            match port.readiness().await {
                Err(ItError::Invalid(message)) if message != "holding slug is required" => {
                    Err(ItError::Denied(
                        "Business readiness is not available for this access. Reopen IT with a Company workspace that can read readiness."
                            .into(),
                    ))
                }
                other => other,
            }
        })
    }

    fn list_pilot_features<'a>(&'a self) -> Fut<'a, Vec<Feature>> {
        Box::pin(async move {
            let port = self.readiness_adapter();
            port.features().await
        })
    }

    fn set_pilot_rollout<'a>(
        &'a self,
        feature: &'a Feature,
        state: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RolloutReceipt> {
        Box::pin(async move {
            let port = self.readiness_adapter();
            port.set_rollout(feature, state, reason, key).await
        })
    }

    fn get_platform_health<'a>(&'a self) -> Fut<'a, PlatformHealth> {
        Box::pin(async move {
            let port = self.readiness_adapter();
            port.platform_health().await
        })
    }

    fn readiness_scope_stamp(&self) -> String {
        self.scope_stamp()
    }

    fn get_usage<'a>(&'a self, month: &'a str) -> Fut<'a, UsageReport> {
        Box::pin(async move {
            let port = self.usage_adapter();
            port.usage(month).await
        })
    }

    fn get_platform_usage<'a>(
        &'a self,
        month: &'a str,
        holding_id: Option<&'a str>,
    ) -> Fut<'a, UsageReport> {
        Box::pin(async move {
            let port = self.usage_adapter();
            port.platform_usage(month, holding_id).await
        })
    }

    fn usage_scope_stamp(&self) -> String {
        self.scope_stamp()
    }

    fn list_directory<'a>(&'a self) -> DirFut<'a, DirectoryData> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.list_directory().await
        })
    }

    fn retry_job<'a>(&'a self, job: &'a DirJob, key: &'a str) -> DirFut<'a, DirReceipt> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.retry_job(job, key).await
        })
    }

    fn cancel_job<'a>(&'a self, job: &'a DirJob, key: &'a str) -> DirFut<'a, DirReceipt> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.cancel_job(job, key).await
        })
    }

    fn refresh_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirRefresh> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.refresh_connection(connection, key).await
        })
    }

    fn configure_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        write_enabled: bool,
        key: &'a str,
    ) -> DirFut<'a, bool> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.configure_connection(connection, write_enabled, key).await
        })
    }

    fn preview_directory_change<'a>(&'a self, change: &'a DirChange) -> DirFut<'a, DirPreview> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.preview_change(change).await
        })
    }

    fn submit_directory_change<'a>(
        &'a self,
        change: &'a DirChange,
        token: &'a str,
        direct: bool,
        key: &'a str,
    ) -> DirFut<'a, DirSubmit> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.submit_change(change, token, direct, key).await
        })
    }

    fn apply_directory_review<'a>(
        &'a self,
        job: &'a DirJob,
        decision: &'a str,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.apply_review(job, decision, key).await
        })
    }

    fn save_directory_connection<'a>(
        &'a self,
        input: &'a DirConnectionInput,
        key: &'a str,
    ) -> DirFut<'a, DirSaveReceipt> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.save_connection(input, key).await
        })
    }

    fn test_directory_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirTestReceipt> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.test_connection(connection, key).await
        })
    }

    fn activate_directory_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.activate_connection(connection, key).await
        })
    }

    fn disable_directory_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        Box::pin(async move {
            let port = self.directory_adapter();
            port.disable_connection(connection, key).await
        })
    }

    fn directory_scope_stamp(&self) -> String {
        self.scope_stamp()
    }

    fn list_resources<'a>(&'a self) -> ResFut<'a, ResourcesData> {
        Box::pin(async move {
            let port = self.resources_adapter();
            port.list_resources().await
        })
    }

    fn retry_operation<'a>(
        &'a self,
        operation: &'a ResOperation,
        key: &'a str,
    ) -> ResFut<'a, ResReceipt> {
        Box::pin(async move {
            let port = self.resources_adapter();
            port.retry_operation(operation, key).await
        })
    }

    fn preview_provisioning<'a>(
        &'a self,
        input: &'a ResProvisioning,
    ) -> ResFut<'a, ResPreview> {
        Box::pin(async move {
            let port = self.resources_adapter();
            port.preview_provisioning(input).await
        })
    }

    fn apply_provisioning<'a>(
        &'a self,
        input: &'a ResProvisioning,
        token: &'a str,
        key: &'a str,
    ) -> ResFut<'a, ResApply> {
        Box::pin(async move {
            let port = self.resources_adapter();
            port.apply_provisioning(input, token, key).await
        })
    }

    fn resources_scope_stamp(&self) -> String {
        self.scope_stamp()
    }

    fn list_settings<'a>(&'a self) -> SetFut<'a, SettingsData> {
        Box::pin(async move {
            let port = self.settings_adapter();
            port.list_settings().await
        })
    }

    fn propose_mapping<'a>(
        &'a self,
        proposal: &'a MappingProposal,
        key: &'a str,
    ) -> SetFut<'a, SetReceipt> {
        Box::pin(async move {
            let port = self.settings_adapter();
            port.propose_mapping(proposal, key).await
        })
    }

    fn settings_scope_stamp(&self) -> String {
        self.scope_stamp()
    }

    fn list_gpo_overview<'a>(&'a self) -> GpoFut<'a, GpoOverview> {
        Box::pin(async move {
            let port = self.gpo_adapter();
            port.list_gpo().await
        })
    }

    fn preview_gpo_policy<'a>(&'a self, input: &'a GpoPolicyInput) -> GpoFut<'a, GpoPreview> {
        Box::pin(async move {
            let port = self.gpo_adapter();
            port.preview_policy(input).await
        })
    }

    fn publish_gpo_policy<'a>(
        &'a self,
        input: &'a GpoPolicyInput,
        token: &'a str,
        key: &'a str,
    ) -> GpoFut<'a, GpoReceipt> {
        Box::pin(async move {
            let port = self.gpo_adapter();
            port.publish_policy(input, token, key).await
        })
    }

    fn gpo_scope_stamp(&self) -> String {
        self.scope_stamp()
    }
}

impl<T: Transport + Send + Sync> crate::approvals::ApprovalPort for HttpItPort<T> {
    fn list_queue<'a>(&'a self) -> crate::approvals::ApprovalFut<'a, ApprovalQueue> {
        self.list_approvals()
    }

    fn get_evidence<'a>(
        &'a self,
        kind: &'a str,
        record_id: &'a str,
    ) -> crate::approvals::ApprovalFut<'a, ApprovalEvidence> {
        self.get_approval_evidence(kind, record_id)
    }

    fn reroute_approval<'a>(
        &'a self,
        input: &'a RerouteInput,
        key: &'a str,
    ) -> crate::approvals::ApprovalFut<'a, RerouteReceipt> {
        <Self as ItPort>::reroute_approval(self, input, key)
    }

    fn scope_stamp(&self) -> String {
        self.scope_stamp()
    }
}

impl<T: Transport + Send + Sync> AiAdminPort for HttpItPort<T> {
    fn load<'a>(&'a self) -> AiFut<'a, AiOverview> {
        self.ai_overview()
    }

    fn discover<'a>(&'a self, input: &'a AiDiscoveryInput) -> AiFut<'a, AiDiscovery> {
        self.ai_discover(input)
    }

    fn save<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a AiConnectionInput,
        key: &'a str,
    ) -> AiFut<'a, AiSaveReceipt> {
        self.ai_save(id, input, key)
    }

    fn test<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> AiFut<'a, AiTestReceipt> {
        self.ai_test(id, expected_version, key)
    }

    fn activate<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> AiFut<'a, AiVersionReceipt> {
        self.ai_activate(id, expected_version, key)
    }

    fn set_disabled<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        disable_uses: bool,
        remove: bool,
        key: &'a str,
    ) -> AiFut<'a, AiVersionReceipt> {
        self.ai_set_disabled(id, expected_version, disable_uses, remove, key)
    }

    fn select<'a>(&'a self, input: &'a AiSelectionInput, key: &'a str) -> AiFut<'a, i64> {
        self.ai_select(input, key)
    }
}

impl<T: Transport + Send + Sync> NotificationPort for HttpItPort<T> {
    fn get_settings<'a>(&'a self) -> PushFut<'a, PushSettings> {
        self.get_notification_settings()
    }

    fn save_preferences<'a>(
        &'a self,
        input: &'a PushPreferenceInput,
        key: &'a str,
    ) -> PushFut<'a, ()> {
        self.save_notification_preferences(input, key)
    }

    fn scope_stamp(&self) -> String {
        self.scope_stamp()
    }
}

impl<T: Transport + Send + Sync> ExecutivePort for HttpItPort<T> {
    fn library<'a>(&'a self) -> ExecutiveFut<'a, ExecutiveLibrary> {
        self.list_executive_reports()
    }

    fn view<'a>(&'a self, report_id: &'a str) -> ExecutiveFut<'a, ReportView> {
        self.get_executive_report(report_id)
    }

    fn data<'a>(&'a self, report_id: &'a str) -> ExecutiveFut<'a, ReportData> {
        self.get_executive_data(report_id)
    }

    fn recipients<'a>(
        &'a self,
        report_id: &'a str,
        query: &'a str,
    ) -> ExecutiveFut<'a, Vec<Recipient>> {
        self.search_executive_recipients(report_id, query)
    }

    fn preview_contexts<'a>(
        &'a self,
        report_id: &'a str,
        recipient_id: &'a str,
    ) -> ExecutiveFut<'a, Vec<PreviewContextChoice>> {
        self.get_executive_preview_contexts(report_id, recipient_id)
    }

    fn create<'a>(&'a self, title: &'a str, key: &'a str) -> ExecutiveFut<'a, String> {
        self.create_executive_report(title, key)
    }

    fn preview<'a>(&'a self, request: &'a ShareRequest) -> ExecutiveFut<'a, SharePreview> {
        self.preview_executive_share(request)
    }

    fn share<'a>(&'a self, request: &'a ShareRequest, key: &'a str) -> ExecutiveFut<'a, String> {
        self.share_executive_report(request, key)
    }

    fn revoke_share<'a>(
        &'a self,
        report_id: &'a str,
        share_id: &'a str,
        key: &'a str,
    ) -> ExecutiveFut<'a, String> {
        self.revoke_executive_share(report_id, share_id, key)
    }

    fn save<'a>(&'a self, request: &'a SaveRequest, key: &'a str) -> ExecutiveFut<'a, i64> {
        self.save_executive_report(request, key)
    }

    fn restore<'a>(
        &'a self,
        report_id: &'a str,
        version: i64,
        expected_version: i64,
        key: &'a str,
    ) -> ExecutiveFut<'a, i64> {
        self.restore_executive_report(report_id, version, expected_version, key)
    }

    fn scope_stamp(&self) -> String {
        self.scope_stamp()
    }
}

impl<T: Transport + Send + Sync> ReadinessPort for HttpItPort<T> {
    fn readiness<'a>(&'a self) -> Fut<'a, Readiness> {
        self.get_readiness()
    }

    fn features<'a>(&'a self) -> Fut<'a, Vec<Feature>> {
        self.list_pilot_features()
    }

    fn set_rollout<'a>(
        &'a self,
        feature: &'a Feature,
        state: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RolloutReceipt> {
        self.set_pilot_rollout(feature, state, reason, key)
    }

    fn platform_health<'a>(&'a self) -> Fut<'a, PlatformHealth> {
        self.get_platform_health()
    }

    fn scope_stamp(&self) -> String {
        self.scope_stamp()
    }
}

impl<T: Transport + Send + Sync> UsagePort for HttpItPort<T> {
    fn usage<'a>(&'a self, month: &'a str) -> UsageFut<'a, UsageReport> {
        self.get_usage(month)
    }

    fn platform_usage<'a>(
        &'a self,
        month: &'a str,
        holding_id: Option<&'a str>,
    ) -> UsageFut<'a, UsageReport> {
        self.get_platform_usage(month, holding_id)
    }

    fn scope_stamp(&self) -> String {
        self.scope_stamp()
    }
}

fn detail_id(detail: &AgentDetail) -> &str {
    match detail {
        AgentDetail::Version(row) => &row.id,
        AgentDetail::Pool(row) => &row.id,
        AgentDetail::Assignment(row) => &row.id,
        AgentDetail::Invocation(row) => &row.id,
        AgentDetail::Session(row) => &row.id,
    }
}

#[cfg(test)]
mod revoke_tests {
    use super::*;

    fn sample() -> Assignment {
        Assignment {
            id: "as-1".to_owned(),
            user_id: "u-1".to_owned(),
            role: "role-admin".to_owned(),
            scope_kind: "company".to_owned(),
            source: "manual".to_owned(),
            version: 3,
            active: true,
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
    fn reason_bounds_match_server_window() {
        assert!(!revoke_reason_ok(""));
        assert!(!revoke_reason_ok("ab"));
        assert!(!revoke_reason_ok("  ab  "));
        assert!(revoke_reason_ok("abc"));
        assert!(revoke_reason_ok("  abc  "));
        assert!(revoke_reason_ok("ab\u{1f600}"));
        assert!(!revoke_reason_ok("\u{1f600}"));
        assert!(!revoke_reason_ok("a\tbc"));
        assert!(revoke_reason_ok(&"x".repeat(1000)));
        assert!(!revoke_reason_ok(&"x".repeat(1001)));
    }

    #[test]
    fn key_is_stable_scoped_and_well_formed() {
        let assignment = sample();
        let key = revoke_key(&assignment, "Left the company");
        assert_eq!(key, revoke_key(&assignment, "  Left the company  "));
        assert_ne!(key, revoke_key(&assignment, "Role moved elsewhere"));
        assert!(valid_command_key(&key));
        assert!(key.len() <= 180);
        assert!(key.starts_with("erpx-v1-"));
        assert!(!valid_command_key("short"));
        assert!(!valid_command_key("bad key with spaces"));
        let mut changed = sample();
        changed.version = 4;
        assert_ne!(key, revoke_key(&changed, "Left the company"));
    }

    fn agent_sample() -> AgentAssign {
        AgentAssign {
            id: "aga-1".to_owned(),
            agent_version_id: "av-1".to_owned(),
            version_number: 2,
            agent_name: "Support agent".to_owned(),
            pool_id: "pool-1".to_owned(),
            user_id: "u-1".to_owned(),
            scope_path: "/work".to_owned(),
            status: "active".to_owned(),
            effective_status: "active".to_owned(),
            version: 3,
            created_at: 100,
            updated_at: 200,
        }
    }

    #[test]
    fn agent_revoke_key_is_stable_scoped_and_well_formed() {
        let assign = agent_sample();
        let key = agent_revoke_key(&assign, "No longer needed");
        assert_eq!(key, agent_revoke_key(&assign, "  No longer needed  "));
        assert_ne!(key, agent_revoke_key(&assign, "Different reason"));
        assert!(valid_command_key(&key));
        assert!(key.len() <= 180);
        assert!(key.starts_with("erpx-v1-"));
        let mut changed = agent_sample();
        changed.version = 4;
        assert_ne!(key, agent_revoke_key(&changed, "No longer needed"));
        assert_ne!(key, revoke_key(
            &Assignment {
                id: "aga-1".to_owned(),
                user_id: "u-1".to_owned(),
                role: "role-admin".to_owned(),
                scope_kind: "company".to_owned(),
                source: "manual".to_owned(),
                version: 3,
                active: true,
                company_id: "co-1".to_owned(),
                branch_id: None,
                scope_node_id: None,
                valid_from: 10,
                valid_until: 20,
                revoked_at: None,
                person_id: None,
                connection_id: None,
                identity_status: None,
                login_policy: None,
                group_name: None,
                connection_status: None,
                directory_enabled: None,
            },
            "No longer needed",
        ));
    }

    #[test]
    fn agent_revoke_body_carries_assignment_revoke_command() {
        let assign = agent_sample();
        let body: Value =
            serde_json::from_str(&agent_revoke_body(&assign, "  No longer needed  "))
                .expect("body json");
        assert_eq!(body.get("id").and_then(Value::as_str), Some("aga-1"));
        assert_eq!(
            body.get("entity").and_then(Value::as_str),
            Some("assignment")
        );
        assert_eq!(body.get("action").and_then(Value::as_str), Some("revoke"));
        assert_eq!(body.get("expectedVersion").and_then(Value::as_i64), Some(3));
        assert_eq!(
            body.get("reason").and_then(Value::as_str),
            Some("No longer needed")
        );
        assert_eq!(body.as_object().map(|row| row.len()), Some(5));
    }

    #[test]
    fn status_mapping_separates_conflict_from_unavailable() {
        assert_eq!(
            map_status(409, "{\"error\":{\"message\":\"stale version\"}}"),
            ItError::Conflict("stale version".to_owned())
        );
        assert_eq!(
            map_status(422, "{\"error\":{\"message\":\"bad change\"}}"),
            ItError::Invalid("bad change".to_owned())
        );
        assert_eq!(
            map_status(503, ""),
            ItError::Unavailable("http 503".to_owned())
        );
        assert_eq!(map_status(401, ""), ItError::Unauthorized);
        assert_eq!(
            map_status(403, "{\"error\":{\"message\":\"no access\"}}"),
            ItError::Denied("no access".to_owned())
        );
        assert_eq!(
            map_status(
                422,
                "{\"error\":{\"code\":\"COMPANY_READINESS_ACCESS_REQUIRED\",\"message\":\"no access\"}}"
            ),
            ItError::Denied("no access".to_owned())
        );
    }
}

#[cfg(test)]
mod access_tests {
    use super::*;

    fn snapshot() -> AccessSnapshot {
        AccessSnapshot {
            subjects: vec![
                AccessSubject {
                    id: "employee:p-1".to_owned(),
                    name: "Ada".to_owned(),
                    email: "ada@example.test".to_owned(),
                    kind: "internal".to_owned(),
                    status: "active".to_owned(),
                    has_user: true,
                },
                AccessSubject {
                    id: "employee:p-2".to_owned(),
                    name: "Ben".to_owned(),
                    email: String::new(),
                    kind: "internal".to_owned(),
                    status: "active".to_owned(),
                    has_user: false,
                },
                AccessSubject {
                    id: "employee:p-3".to_owned(),
                    name: "Cyd".to_owned(),
                    email: "cyd@example.test".to_owned(),
                    kind: "internal".to_owned(),
                    status: "active".to_owned(),
                    has_user: false,
                },
            ],
            roles: vec![AccessRole {
                id: "custom_read".to_owned(),
                name: "Read only".to_owned(),
                revision: 2,
                built_in: false,
                permissions: vec!["module.collaboration.read".to_owned()],
                grantable_permissions: Vec::new(),
                scopes: vec!["holding".to_owned()],
            }],
            units: vec![AccessUnit {
                id: "branch-1".to_owned(),
                name: "North".to_owned(),
                kind: "branch".to_owned(),
                branch_id: None,
            }],
            permissions: vec![
                AccessPermission {
                    id: "module.collaboration.read".to_owned(),
                    label: "Read collaboration".to_owned(),
                },
                AccessPermission {
                    id: "company.owner".to_owned(),
                    label: "Owner".to_owned(),
                },
            ],
            can_apply: true,
            authorizing_until: 1_900_000_000_000,
        }
    }

    fn texts(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }


    #[test]
    fn account_change_is_fail_closed() {
        let snap = snapshot();
        let change = new_account_change(&snap, "Ada Person", " ada@example.test ", "New starter")
            .expect("valid account change");
        assert_eq!(change["operation"], "account");
        assert_eq!(change["name"], "Ada Person");
        assert_eq!(change["email"], "ada@example.test");
        assert_eq!(change["reason"], "New starter");
        assert!(new_account_change(&snap, "A", "ada@example.test", "New starter").is_none());
        assert!(new_account_change(&snap, "Ada Person", "adaexample.test", "New starter").is_none());
        assert!(new_account_change(&snap, "Ada Person", "ada@example", "New starter").is_none());
        assert!(new_account_change(&snap, "Ada Person", "@example.test", "New starter").is_none());
        assert!(new_account_change(&snap, "Ada Person", "ada@.example.test", "New starter").is_none());
        assert!(new_account_change(&snap, "Ada Person", "ada@example.test.", "New starter").is_none());
        assert!(new_account_change(&snap, "Ada Person", "ada lovelace@example.test", "New starter").is_none());
        assert!(new_account_change(&snap, "Ada Person", "ada@extra@example.test", "New starter").is_none());
        assert!(new_account_change(&snap, "Ada Person", "ada@example.test", "wh").is_none());
        assert!(new_account_change(&snap, "Ada Person", "ada@example.test", "a\u{7}b").is_none());
        let mut denied = snapshot();
        denied.can_apply = false;
        assert!(new_account_change(&denied, "Ada Person", "ada@example.test", "New starter").is_none());
    }

    #[test]
    fn role_change_uses_only_snapshot_permissions() {
        let snap = snapshot();
        let change = new_role_change(
            &snap,
            "Support reader",
            &texts(&["module.collaboration.read"]),
            &texts(&["department", "holding"]),
            "Cover team inbox",
        )
        .expect("valid role change");
        assert_eq!(change["operation"], "role");
        assert_eq!(change["expectedVersion"], 0);
        assert_eq!(
            change["scopes"],
            serde_json::json!(["holding", "department"])
        );
        assert!(
            new_role_change(
                &snap,
                "Support reader",
                &texts(&["company.owner"]),
                &texts(&["holding"]),
                "Cover team inbox",
            )
            .is_none()
        );
        assert!(
            new_role_change(
                &snap,
                "Support reader",
                &texts(&["module.unknown.read"]),
                &texts(&["holding"]),
                "Cover team inbox",
            )
            .is_none()
        );
        assert!(
            new_role_change(
                &snap,
                "x",
                &texts(&["module.collaboration.read"]),
                &texts(&["holding"]),
                "Cover team inbox",
            )
            .is_none()
        );
        let mut denied = snapshot();
        denied.can_apply = false;
        assert!(
            new_role_change(
                &denied,
                "Support reader",
                &texts(&["module.collaboration.read"]),
                &texts(&["holding"]),
                "Cover team inbox",
            )
            .is_none()
        );
    }

    #[test]
    fn role_edit_change_is_fail_closed() {
        let snap = snapshot();
        let change = new_role_edit_change(
            &snap,
            "custom_read",
            "Support reader",
            &texts(&["module.collaboration.read"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .expect("valid role edit");
        assert_eq!(change["operation"], "role");
        assert_eq!(change["id"], "custom_read");
        assert_eq!(change["expectedVersion"], 2);
        let created = new_role_change(
            &snap,
            "Support reader",
            &texts(&["module.collaboration.read"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .expect("valid role create");
        assert!(created.get("id").is_none());
        assert_eq!(created["expectedVersion"], 0);
        assert!(
            new_role_edit_change(
                &snap,
                "missing_role",
                "Support reader",
                &texts(&["module.collaboration.read"]),
                &texts(&["holding"]),
                "Cover team inbox",
            )
            .is_none()
        );
        let mut built = snapshot();
        built.roles[0].built_in = true;
        assert!(
            new_role_edit_change(
                &built,
                "custom_read",
                "Support reader",
                &texts(&["module.collaboration.read"]),
                &texts(&["holding"]),
                "Cover team inbox",
            )
            .is_none()
        );
        let mut prefixed = snapshot();
        prefixed.roles[0].id = "reader".to_owned();
        assert!(
            new_role_edit_change(
                &prefixed,
                "reader",
                "Support reader",
                &texts(&["module.collaboration.read"]),
                &texts(&["holding"]),
                "Cover team inbox",
            )
            .is_none()
        );
        assert!(
            new_role_edit_change(
                &snap,
                "custom_read",
                "Support reader",
                &texts(&["company.owner"]),
                &texts(&["holding"]),
                "Cover team inbox",
            )
            .is_none()
        );
        let mut denied = snapshot();
        denied.can_apply = false;
        assert!(
            new_role_edit_change(
                &denied,
                "custom_read",
                "Support reader",
                &texts(&["module.collaboration.read"]),
                &texts(&["holding"]),
                "Cover team inbox",
            )
            .is_none()
        );
    }

    #[test]
    fn grant_change_is_fail_closed() {
        let snap = snapshot();
        let change = new_grant_change(
            &snap,
            "employee:p-1",
            "custom_read",
            "holding",
            None,
            1_800_000_000_000,
            "Join support rota",
        )
        .expect("valid grant change");
        assert_eq!(change["operation"], "grant");
        assert_eq!(change["scopeNodeId"], Value::Null);
        assert!(
            new_grant_change(
                &snap,
                "employee:p-2",
                "custom_read",
                "holding",
                None,
                1_800_000_000_000,
                "Join support rota",
            )
            .is_none()
        );
        assert!(
            new_grant_change(
                &snap,
                "employee:p-1",
                "custom_read",
                "holding",
                Some("branch-1"),
                1_800_000_000_000,
                "Join support rota",
            )
            .is_none()
        );
        assert!(
            new_grant_change(
                &snap,
                "employee:p-1",
                "custom_read",
                "branch",
                Some("branch-1"),
                1_800_000_000_000,
                "Join support rota",
            )
            .is_none()
        );
        assert!(
            new_grant_change(
                &snap,
                "employee:p-1",
                "custom_read",
                "holding",
                None,
                1_900_000_000_001,
                "Join support rota",
            )
            .is_none()
        );
    }

    #[test]
    fn invite_change_is_fail_closed() {
        let snap = snapshot();
        assert!(
            new_invite_change(
                &snap,
                "employee:p-3",
                "custom_read",
                "branch",
                Some("branch-1"),
                1_800_000_000_000,
                "Join support rota",
            )
            .is_none()
        );
        let change = new_invite_change(
            &snap,
            "employee:p-3",
            "custom_read",
            "holding",
            None,
            1_800_000_000_000,
            "Join support rota",
        )
        .expect("valid invite change");
        assert_eq!(change["operation"], "invite");
        assert_eq!(change["subjectId"], "employee:p-3");
        assert!(
            new_invite_change(
                &snap,
                "employee:p-1",
                "custom_read",
                "holding",
                None,
                1_800_000_000_000,
                "Join support rota",
            )
            .is_none()
        );
        assert!(
            new_invite_change(
                &snap,
                "employee:p-2",
                "custom_read",
                "holding",
                None,
                1_800_000_000_000,
                "Join support rota",
            )
            .is_none()
        );
        assert!(
            new_invite_change(
                &snap,
                "employee:p-3",
                "custom_read",
                "holding",
                None,
                1_900_000_000_001,
                "Join support rota",
            )
            .is_none()
        );
        assert!(
            new_grant_change(
                &snap,
                "employee:p-3",
                "custom_read",
                "holding",
                None,
                1_800_000_000_000,
                "Join support rota",
            )
            .is_none()
        );
        let _ = change;
    }

    #[test]
    fn token_and_text_windows_match_server() {
        assert!(valid_preview_token("3f2504e0-4f89-11d3-9a0c-0305e82c3301"));
        assert!(!valid_preview_token("3f2504e0-4f89-11d3-9a0c-0305e82c330"));
        assert!(!valid_preview_token("not-a-token"));
        assert!(people_text_ok("abc", 3, 1000));
        assert!(!people_text_ok("ab", 3, 1000));
        assert!(!people_text_ok("a\tbc", 3, 1000));
        assert!(people_text_ok("  abc  ", 3, 1000));
    }

    #[test]
    fn local_millis_parses_and_formats_utc() {
        assert_eq!(parse_local_millis("1970-01-01T00:00"), Some(0));
        assert_eq!(
            parse_local_millis("2024-02-29T12:30:15"),
            Some(1_709_209_815_000)
        );
        assert_eq!(parse_local_millis("2023-02-29T12:30"), None);
        assert_eq!(parse_local_millis("2024-13-01T12:30"), None);
        assert_eq!(parse_local_millis("2024-01-01T24:00"), None);
        assert_eq!(parse_local_millis("2024-01-01"), None);
        assert_eq!(format_millis(0), "1970-01-01 00:00 UTC");
        assert_eq!(format_millis(1_709_209_815_000), "2024-02-29 12:30 UTC");
    }

    #[test]
    fn snapshot_rows_parse_tolerantly_and_drop_protected() {
        let row = serde_json::json!({"id": "module.x.read", "label": "X read"});
        assert!(permission_of(&row).is_some());
        let owned = serde_json::json!({"id": "company.owner", "label": "Owner"});
        assert!(permission_of(&owned).is_none());
        let subject = serde_json::json!({"id": "employee:p-9", "email": "p9@example.test", "kind": "internal", "status": "active"});
        let parsed = subject_of(&subject).expect("subject row");
        assert_eq!(parsed.name, "p9@example.test");
        assert!(!parsed.has_user);
    }
}

#[cfg(test)]
mod agent_tests {
    use super::*;
    use erpx_client::{Transport, TransportResponse};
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
        log: Arc<Mutex<Vec<(String, String, String)>>>,
        post_headers: Arc<Mutex<Vec<Vec<(String, String)>>>>,
        get_headers: Arc<Mutex<Vec<Vec<(String, String)>>>>,
        get_body: String,
        post_body: String,
        status: u16,
    }

    impl Rec {
        fn new(get_body: &str, post_body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                post_headers: Arc::new(Mutex::new(Vec::new())),
                get_headers: Arc::new(Mutex::new(Vec::new())),
                get_body: get_body.to_owned(),
                post_body: post_body.to_owned(),
                status: 200,
            }
        }
        fn calls(&self) -> Vec<(String, String, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.get_headers
                .lock()
                .expect("log lock")
                .push(headers.to_vec());
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                String::new(),
            ));
            Ok(TransportResponse {
                status: self.status,
                body: self.get_body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.post_headers
                .lock()
                .expect("log lock")
                .push(headers.to_vec());
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                body.to_owned(),
            ));
            Ok(TransportResponse {
                status: self.status,
                body: self.post_body.clone(),
            })
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.post_headers
                .lock()
                .expect("log lock")
                .push(headers.to_vec());
            self.log.lock().expect("log lock").push((
                "PATCH".to_owned(),
                url.to_owned(),
                body.to_owned(),
            ));
            Ok(TransportResponse {
                status: self.status,
                body: self.post_body.clone(),
            })
        }
    }

    fn workspace_body() -> String {
        serde_json::json!({
            "data": {
                "agents": [{"id": "ag-1", "name": "Helper", "status": "approved", "version": 1, "created_at": 10, "updated_at": 11, "purpose": "SECRET_PURPOSE"}],
                "versions": [{"id": "v-1", "agent_id": "ag-1", "agent_name": "Helper", "version_number": 2, "prompt": "SECRET_PROMPT", "allowed_sources_json": "SECRET_SOURCES", "status": "approved", "version": 3, "created_at": 20, "updated_at": 21}],
                "pools": [{"id": "pool-1", "name": "Ops", "status": "active", "version": 1, "created_at": 30, "updated_at": 31}],
                "assignments": [{"id": "asg-1", "agent_version_id": "v-1", "version_number": 2, "agent_name": "Helper", "pool_id": "pool-1", "user_id": null, "scope_path": "/holdings/acme", "status": "active", "version": 1, "created_at": 40, "updated_at": 41}],
                "invocations": [{"id": "inv-1", "session_id": "sess-1", "turn_id": "turn-1", "user_id": "u-1", "agent_version_id": "v-1", "outcome": "succeeded", "input_tokens": 12, "output_tokens": null, "created_at": 50, "question_digest": "SECRET_DIGEST", "error": "SECRET_ERROR"}],
                "people": [],
                "members": [{"id": "m-1", "pool_id": "pool-1", "user_id": "u-9", "revoked_at": null}, {"id": "m-2", "pool_id": "pool-1", "user_id": "u-old", "revoked_at": 99}],
                "poolHistory": [],
                "sessions": [{"id": "sess-1", "user_id": "u-1", "assignment_id": "iam-1", "agent_assignment_id": "asg-1", "conversation_key": "conv-1", "generation": 1, "status": "active", "effective_status": "expired", "expires_at": 60, "created_at": 55, "updated_at": 56, "hold_reason": "SECRET_HOLD"}],
            }
        })
        .to_string()
    }

    fn http(rec: Rec) -> HttpItPort<Rec> {
        HttpItPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
    }

    #[test]
    fn server_only_identity_headers_never_sent() {
        let headers = vec![
            ("x-erpx-context-user".to_owned(), "u-1".to_owned()),
            (
                "X-ERPX-Context-Permissions".to_owned(),
                "iam.read".to_owned(),
            ),
            ("x-erpx-context-scope-kind".to_owned(), "holding".to_owned()),
            ("x-erpx-context-scope-node".to_owned(), "node-1".to_owned()),
            ("authorization".to_owned(), "Bearer token".to_owned()),
        ];
        let rec = Rec::new(&workspace_body(), "");
        let port = HttpItPort::new("http://127.0.0.1:4100", "acme", headers, rec);
        let sent = port.send_headers();
        for name in SERVER_ONLY_HEADERS {
            assert!(
                !sent
                    .iter()
                    .any(|(sent_name, _)| sent_name.eq_ignore_ascii_case(name)),
                "leaked {name}"
            );
        }
        assert!(
            sent.iter()
                .any(|(name, value)| name == "authorization" && value == "Bearer token")
        );
    }

    #[test]
    fn stale_identity_headers_never_sent() {
        let headers = vec![
            ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
            ("x-erpx-requested-company".to_owned(), "stale-req".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "stale-branch".to_owned()),
            (
                "x-erpx-workspace-department".to_owned(),
                "stale-dept".to_owned(),
            ),
            ("x-erpx-context-module".to_owned(), "stale-mod".to_owned()),
            (
                "x-erpx-context-destination".to_owned(),
                "stale-dest".to_owned(),
            ),
            ("x-erpx-context-proof".to_owned(), "stale-proof".to_owned()),
            ("authorization".to_owned(), "Bearer token".to_owned()),
        ];
        fn values<'a>(sent: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            sent.iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>()
        }
        let scoped = HttpItPort::new(
            "http://127.0.0.1:4100",
            "acme",
            headers.clone(),
            Rec::new(&workspace_body(), ""),
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
        .send_headers();
        assert_eq!(values(&scoped, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&scoped, "x-erpx-workspace-branch"), vec!["bkk"]);
        assert_eq!(
            values(&scoped, "x-erpx-workspace-department"),
            Vec::<&str>::new()
        );
        for name in IDENTITY_HEADERS {
            assert_eq!(
                values(&scoped, name),
                Vec::<&str>::new(),
                "leaked {name}"
            );
        }
        assert_eq!(values(&scoped, "authorization"), vec!["Bearer token"]);
        let unscoped = HttpItPort::new(
            "http://127.0.0.1:4100",
            "acme",
            headers,
            Rec::new(&workspace_body(), ""),
        )
        .send_headers();
        for name in CTX_HEADERS.iter().chain(IDENTITY_HEADERS.iter()) {
            assert_eq!(
                values(&unscoped, name),
                Vec::<&str>::new(),
                "leaked {name}"
            );
        }
        assert_eq!(values(&unscoped, "authorization"), vec!["Bearer token"]);
    }

    #[test]
    fn scope_stamp_tracks_module_destination_and_proof() {
        fn scoped(context: Context) -> String {
            HttpItPort::new(
                "http://127.0.0.1:4100",
                "acme",
                Vec::new(),
                Rec::new("", ""),
            )
            .with_context(context)
            .scope_stamp()
        }
        let base = || {
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
        };
        let plain = scoped(base());
        assert_eq!(plain, scoped(base()));
        assert_ne!(plain, scoped(base().with_module("it")));
        assert_ne!(plain, scoped(base().with_destination("desk")));
        assert_ne!(plain, scoped(base().with_proof("proof-1")));
        assert_ne!(
            scoped(base().with_proof("proof-1")),
            scoped(base().with_module("it").with_proof("proof-1"))
        );
    }

    #[test]
    fn scope_stamp_frames_absent_and_colliding_selectors() {
        fn plain(slug: &str, selector: Option<&str>) -> HttpItPort<Rec> {
            let headers = selector
                .map(|value| {
                    vec![("x-erpx-requested-company".to_owned(), value.to_owned())]
                })
                .unwrap_or_default();
            HttpItPort::new("http://127.0.0.1:4100", slug, headers, Rec::new("", ""))
        }
        fn effective(slug: &str, selector: &str) -> HttpItPort<Rec> {
            let mut port = plain(slug, None);
            port.headers.push((
                "x-erpx-requested-company".to_owned(),
                selector.to_owned(),
            ));
            port
        }
        assert_eq!(plain("acme", None).scope_stamp(), "4:acme|0|");
        assert_eq!(plain("acme", Some("co-a")).scope_stamp(), "4:acme|0|");
        assert!(plain("acme", Some("co-a"))
            .send_headers()
            .iter()
            .all(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-requested-company")));
        assert_eq!(effective("acme", "a").scope_stamp(), "4:acme|1|1:a;");
        assert_eq!(
            plain("acme|1|1:a;", None).scope_stamp(),
            "11:acme|1|1:a;|0|"
        );
        assert_ne!(
            effective("acme", "a").scope_stamp(),
            plain("acme|1|1:a;", None).scope_stamp()
        );
        assert_ne!(
            effective("acme", "co-a").scope_stamp(),
            effective("acme", "co-b").scope_stamp()
        );
        assert_ne!(effective("acme", "").scope_stamp(), "4:acme|0|");
        let held = HttpItPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            Rec::new("", ""),
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        );
        assert_eq!(
            held.scope_stamp(),
            "39:acme\u{1f}3:co1;4:asg1;1:7;1:3;3:bkk;-;-;-;0|0|"
        );
    }

    #[test]
    fn stale_record_never_sent_direct_or_delegated() {
        fn values<'a>(sent: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            sent.iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>()
        }
        fn record_values(sent: &[(String, String)]) -> Vec<&str> {
            values(sent, "x-erpx-context-record")
        }
        let headers = vec![
            ("x-erpx-context-record".to_owned(), "stale-1".to_owned()),
            ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-2".to_owned()),
            ("authorization".to_owned(), "Bearer token".to_owned()),
            ("x-custom".to_owned(), "keep".to_owned()),
        ];
        let rec = Rec::new(
            r#"{"data":{"companyId":"co1","mappings":[],"groups":[],"roles":[],"nodes":[],"permissions":[]}}"#,
            r#"{"data":{"id":"map-1","status":"pending"}}"#,
        );
        let port = HttpItPort::new("http://127.0.0.1:4100", "acme", headers, rec.clone())
            .with_context(
                Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
                    .expect("context"),
            );
        let sent = port.send_headers();
        assert_eq!(record_values(&sent), Vec::<&str>::new());
        assert_eq!(values(&sent, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&sent, "authorization"), vec!["Bearer token"]);
        port.post(
            "/iam/people-access/preview",
            "{}",
            &[
                (
                    "X-ErPx-Context-Record".to_owned(),
                    "stale-extra".to_owned(),
                ),
                ("content-type".to_owned(), "application/json".to_owned()),
            ],
        )
        .expect("direct post");
        run(port.list_settings()).expect("delegated get");
        let proposal = MappingProposal {
            connection_id: "conn-1".to_owned(),
            group_id: "group-1".to_owned(),
            role_id: "role-1".to_owned(),
            scope_kind: "holding".to_owned(),
            scope_node_id: None,
            valid_until: 99,
            reason: "map group".to_owned(),
            expected_role_revision: 1,
        };
        run(port.propose_mapping(&proposal, "test-key-123")).expect("delegated post");
        let gets = rec.get_headers.lock().expect("log lock").clone();
        assert_eq!(gets.len(), 1);
        assert_eq!(record_values(&gets[0]), Vec::<&str>::new());
        assert_eq!(values(&gets[0], "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&gets[0], "authorization"), vec!["Bearer token"]);
        let posts = rec.post_headers.lock().expect("log lock").clone();
        assert_eq!(posts.len(), 2);
        for sent in &posts {
            assert_eq!(record_values(sent), Vec::<&str>::new());
            assert_eq!(values(sent, "x-erpx-context-company"), vec!["co1"]);
            assert_eq!(values(sent, "authorization"), vec!["Bearer token"]);
        }
        assert_eq!(
            values(&posts[0], "content-type"),
            vec!["application/json"]
        );
    }

    #[test]
    fn workspace_parse_drops_prompt_and_secrets() {
        let rec = Rec::new(&workspace_body(), "");
        let port = http(rec.clone());
        let page = run(port.list_agents()).expect("agents page");
        assert_eq!(page.catalog.len(), 1);
        assert_eq!(page.versions[0].agent_name, "Helper");
        assert_eq!(page.versions[0].version_number, 2);
        assert_eq!(page.pools[0].members, vec!["u-9".to_owned()]);
        assert_eq!(page.assignments[0].pool_id, "pool-1");
        assert_eq!(page.invocations[0].input_tokens, Some(12));
        assert_eq!(page.invocations[0].output_tokens, None);
        assert_eq!(page.sessions[0].effective_status, "expired");
        let shown = format!("{page:?}");
        for secret in [
            "SECRET_PROMPT",
            "SECRET_SOURCES",
            "SECRET_PURPOSE",
            "SECRET_DIGEST",
            "SECRET_ERROR",
            "SECRET_HOLD",
        ] {
            assert!(!shown.contains(secret), "leaked {secret}");
        }
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
        );
    }

    #[test]
    fn record_read_uses_workspace_read_and_bounds_id() {
        let post_body = serde_json::json!({
            "data": {"row": {"id": "inv-1", "turn_id": "turn-1", "outcome": "failed", "user_id": "u-1", "authority_snapshot_json": "SECRET_AUTH"}}
        })
        .to_string();
        let rec = Rec::new(&workspace_body(), &post_body);
        let port = http(rec.clone());
        let detail = run(port.get_agent_record(AgentKind::Invocation, "inv-1"))
            .expect("record")
            .expect("some record");
        assert_eq!(detail_id(&detail), "inv-1");
        assert!(!format!("{detail:?}").contains("SECRET_AUTH"));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/workspace-read"
        );
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].2).expect("post body"),
            serde_json::json!({"kind": "record", "recordKind": "agent_invocation", "id": "inv-1"})
        );
        let bad = run(port.get_agent_record(AgentKind::Session, "bad\nid"));
        assert_eq!(
            bad,
            Err(ItError::Invalid("agent record id is required".to_owned()))
        );
        assert_eq!(rec.calls().len(), 1);
        assert_eq!(AgentKind::parse("agent_pool"), Some(AgentKind::Pool));
        assert_eq!(AgentKind::parse("pool"), None);
        assert!(!agent_id_ok(""));
        assert!(!agent_id_ok(&"x".repeat(201)));
    }

    #[test]
    fn pool_detail_comes_from_discovery() {
        let rec = Rec::new(&workspace_body(), "");
        let port = http(rec);
        let detail = run(port.get_agent_record(AgentKind::Pool, "pool-1"))
            .expect("record")
            .expect("some record");
        match detail {
            AgentDetail::Pool(pool) => {
                assert_eq!(pool.name, "Ops");
                assert_eq!(pool.members, vec!["u-9".to_owned()]);
            }
            other => panic!("unexpected detail {other:?}"),
        }
        let missing = run(port.get_agent_record(AgentKind::Version, "v-none"));
        assert_eq!(missing, Ok(None));
    }

    fn rec_at(status: u16, get_body: &str, post_body: &str) -> Rec {
        Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            post_headers: Arc::new(Mutex::new(Vec::new())),
            get_headers: Arc::new(Mutex::new(Vec::new())),
            get_body: get_body.to_owned(),
            post_body: post_body.to_owned(),
            status,
        }
    }

    struct Down;

    impl Transport for Down {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("down".to_owned())
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("down".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("down".to_owned())
        }
    }

    fn evidence_body() -> String {
        serde_json::json!({
            "data": {
                "evaluatedAt": 99,
                "approval": {
                    "instance": {"id": "ap-1", "company_id": "co-1", "branch_id": null, "department_id": null, "record_type": "expense", "record_id": "exp-1", "phase": "request", "cycle": 0, "requester_user_id": "u-1", "assignee_user_id": null, "state": "pending", "current_step": 0, "blocked_reason": null, "version": 1, "created_at": 10, "updated_at": 11},
                    "steps": [],
                    "history": [],
                    "receipts": [],
                    "audit": [],
                    "outbox": []
                }
            }
        })
        .to_string()
    }

    #[test]
    fn approval_evidence_reads_by_id_route() {
        let rec = rec_at(200, &evidence_body(), "");
        let port = http(rec.clone());
        let evidence = run(port.get_approval_evidence("expense", "exp-1")).expect("evidence");
        assert_eq!(evidence.instance.id, "ap-1");
        assert_eq!(evidence.instance.record_type, "expense");
        assert_eq!(evidence.instance.record_id, "exp-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/workflow/approvals/expense/exp-1/evidence"
        );
        let missing = run(http(rec_at(404, r#"{"error":{"message":"missing"}}"#, ""))
            .get_approval_evidence("expense", "exp-1"));
        assert_eq!(missing, Err(ItError::NotFound));
        let denied = run(http(rec_at(403, r#"{"error":{"message":"denied"}}"#, ""))
            .get_approval_evidence("expense", "exp-1"));
        assert_eq!(denied, Err(ItError::Denied("denied".to_owned())));
        let down = run(
            HttpItPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Down)
                .get_approval_evidence("expense", "exp-1"),
        );
        assert!(matches!(down, Err(ItError::Unavailable(_))));
    }

    #[test]
    fn approval_list_distinguishes_gateway_404_from_typed_and_empty() {
        let bare = run(http(rec_at(404, "Not Found\n", "")).list_approvals());
        assert_eq!(
            bare,
            Err(ItError::Unavailable(
                "approval route is not available through the gateway; reload when the gateway route is active"
                    .to_owned()
            ))
        );
        let typed = run(
            http(rec_at(
                404,
                r#"{"error":{"code":"NOT_FOUND","message":"missing"}}"#,
                "",
            ))
            .list_approvals(),
        );
        assert_eq!(typed, Err(ItError::NotFound));
        let empty = run(http(rec_at(
            200,
            r#"{"data":{"evaluatedAt":2000,"approvals":[]}}"#,
            "",
        ))
        .list_approvals())
        .expect("empty queue");
        assert_eq!(empty.evaluated_at, 2000);
        assert!(empty.approvals.is_empty());
        let bare_evidence =
            run(http(rec_at(404, "Not Found\n", "")).get_approval_evidence("expense", "exp-1"));
        assert_eq!(
            bare_evidence,
            Err(ItError::Unavailable(
                "approval route is not available through the gateway; reload when the gateway route is active"
                    .to_owned()
            ))
        );
    }

    #[test]
    fn readiness_read_invalid_is_denied_at_it_port() {
        let denied = "Business readiness is not available for this access. Reopen IT with a Company workspace that can read readiness.".to_owned();
        let invalid = run(http(rec_at(
            422,
            r#"{"error":{"code":"ORGANIZATION_BUSINESS_READINESS_READ_INVALID","message":"Use one bounded business-readiness read."}}"#,
            "",
        ))
        .get_readiness());
        assert_eq!(invalid, Err(ItError::Denied(denied.clone())));
        let access = run(http(rec_at(
            422,
            r#"{"error":{"code":"COMPANY_READINESS_ACCESS_REQUIRED","message":"No access"}}"#,
            "",
        ))
        .get_readiness());
        assert_eq!(access, Err(ItError::Denied("No access".to_owned())));
        let slug = run(
            HttpItPort::new("http://127.0.0.1:4100", "", Vec::new(), rec_at(200, "{}", ""))
                .get_readiness(),
        );
        assert_eq!(
            slug,
            Err(ItError::Invalid("holding slug is required".to_owned()))
        );
    }

    #[test]
    fn agent_evidence_record_errors_preserve_semantics() {
        let missing = run(http(rec_at(404, "", r#"{"error":{"message":"missing"}}"#))
            .get_agent_record(AgentKind::Invocation, "inv-1"));
        assert_eq!(missing, Ok(None));
        let denied = run(http(rec_at(403, "", r#"{"error":{"message":"denied"}}"#))
            .get_agent_record(AgentKind::Session, "sess-1"));
        assert_eq!(denied, Err(ItError::Denied("denied".to_owned())));
        let down = run(
            HttpItPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Down)
                .get_agent_record(AgentKind::Invocation, "inv-1"),
        );
        assert!(matches!(down, Err(ItError::Unavailable(_))));
    }

    #[test]
    fn agent_detail_duplicate_is_unavailable() {
        let body = serde_json::json!({
            "data": {
                "agents": [],
                "versions": [
                    {"id": "v-1", "agent_id": "ag-1", "agent_name": "Helper", "version_number": 1, "status": "approved", "version": 1, "created_at": 1, "updated_at": 2},
                    {"id": "v-1", "agent_id": "ag-1", "agent_name": "Helper", "version_number": 2, "status": "approved", "version": 1, "created_at": 1, "updated_at": 2}
                ],
                "pools": [
                    {"id": "pool-1", "name": "Ops", "status": "active", "version": 1, "created_at": 1, "updated_at": 2},
                    {"id": "pool-1", "name": "Ops", "status": "active", "version": 1, "created_at": 1, "updated_at": 2}
                ],
                "assignments": [],
                "invocations": [],
                "members": [],
                "sessions": []
            }
        })
        .to_string();
        let port = http(rec_at(200, &body, ""));
        assert_eq!(
            run(port.get_agent_record(AgentKind::Version, "v-1")),
            Err(ItError::Unavailable("duplicate agent record".to_owned()))
        );
        assert_eq!(
            run(port.get_agent_record(AgentKind::Pool, "pool-1")),
            Err(ItError::Unavailable("duplicate agent record".to_owned()))
        );
    }

    #[test]
    fn preview_sends_stable_idempotency_key() {
        let receipt = r#"{"data":{"token":"123e4567-e89b-42d3-a456-426614174000","summary":"ok","expiresAt":99}}"#;
        let rec = Rec::new("", receipt);
        let port = http(rec.clone());
        let change = serde_json::json!({"operation": "account", "name": "Ada Person", "email": "ada@example.test", "reason": "New starter"});
        let preview = run(port.preview_access_change(&change)).expect("preview");
        assert_eq!(preview.token, "123e4567-e89b-42d3-a456-426614174000");
        let sent = rec.post_headers.lock().expect("log lock").clone();
        assert_eq!(sent.len(), 1);
        let key = sent[0]
            .iter()
            .find(|(name, _)| name == "idempotency-key")
            .map(|(_, value)| value.clone())
            .expect("idempotency-key header");
        assert!(valid_command_key(&key));
        let body = serde_json::json!({ "change": change }).to_string();
        assert_eq!(key, access_preview_key(&body));
        let other = serde_json::json!({"operation": "account", "name": "Ben Person", "email": "ada@example.test", "reason": "New starter"});
        let other_body = serde_json::json!({ "change": other }).to_string();
        assert_ne!(key, access_preview_key(&other_body));
        run(port.preview_access_change(&change)).expect("preview retry");
        let all = rec.post_headers.lock().expect("log lock").clone();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0], all[1]);
    }

    #[test]
    fn assignment_duplicate_is_unavailable() {
        let body = r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","scope_kind":"company","source":"manual","version":3,"active":true},{"id":"as-1","user_id":"u-2","role":"role-viewer","scope_kind":"branch","source":"directory","version":1,"active":false}]}}"#;
        let port = http(rec_at(200, body, ""));
        assert_eq!(
            run(port.get_assignment("as-1")),
            Err(ItError::Unavailable("duplicate assignment".to_owned()))
        );
    }

    #[test]
    fn assignment_other_company_unavailable_branch_id_accepted() {
        fn scoped(body: &str) -> HttpItPort<Rec> {
            HttpItPort::new(
                "http://127.0.0.1:4100",
                "acme",
                Vec::new(),
                rec_at(200, body, ""),
            )
            .with_context(
                Context::new("co-1", "asg1", 7, 3, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
        }
        let bad = ItError::Unavailable("malformed assignment row".to_owned());
        let matching = r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","company_id":"co-1","branch_id":"branch-1","scope_kind":"branch","source":"manual","version":3,"active":true},{"id":"as-2","user_id":"u-2","role":"role-viewer","company_id":"co-1","branch_id":null,"scope_kind":"holding","source":"manual","version":1,"active":true}]}}"#;
        let page = run(scoped(matching).list_assignments()).expect("matching page");
        assert_eq!(page.items.len(), 2);
        let found = run(scoped(matching).get_assignment("as-1"))
            .expect("matching read")
            .expect("some assignment");
        assert_eq!(found.id, "as-1");
        let other_company = r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","company_id":"co-2","branch_id":"branch-1","scope_kind":"branch","source":"manual","version":3,"active":true}]}}"#;
        assert_eq!(run(scoped(other_company).list_assignments()), Err(bad.clone()));
        assert_eq!(run(scoped(other_company).get_assignment("as-1")), Err(bad.clone()));
        let other_branch = r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","company_id":"co-1","branch_id":"branch-2","scope_kind":"branch","source":"manual","version":3,"active":true}]}}"#;
        let page = run(scoped(other_branch).list_assignments()).expect("branch id page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].branch_id.as_deref(), Some("branch-2"));
        let found = run(scoped(other_branch).get_assignment("as-1"))
            .expect("branch id read")
            .expect("some assignment");
        assert_eq!(found.branch_id.as_deref(), Some("branch-2"));
        let entry_other_company = r#"{"data":{"entry":{"id":"entry-1","label":"Ada"},"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","company_id":"co-2","scope_kind":"company","source":"manual","version":3,"active":true}],"linked":[]}}"#;
        assert_eq!(run(scoped(entry_other_company).get_entry("entry-1")), Err(bad));
        let unscoped = r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","scope_kind":"company","source":"manual","version":3,"active":true}]}}"#;
        let page = run(scoped(unscoped).list_assignments()).expect("absent scope fields stay readable");
        assert_eq!(page.items.len(), 1);
    }

    #[test]
    fn entry_detail_mismatched_id_is_unavailable_and_denied_stays_denied() {
        let matching =
            r#"{"data":{"entry":{"id":"entry-1","label":"Ada"},"assignments":[],"linked":[]}}"#;
        let port = http(rec_at(200, matching, ""));
        let detail = run(port.get_entry("entry-1"))
            .expect("entry read")
            .expect("some entry");
        assert_eq!(detail.entry.id, "entry-1");
        let mismatched =
            r#"{"data":{"entry":{"id":"entry-other","label":"Other"},"assignments":[],"linked":[]}}"#;
        let port = http(rec_at(200, mismatched, ""));
        assert_eq!(
            run(port.get_entry("entry-1")),
            Err(ItError::Unavailable("malformed entry record".to_owned()))
        );
        let denied = run(http(rec_at(403, r#"{"error":{"message":"denied"}}"#, ""))
            .get_entry("entry-1"));
        assert_eq!(denied, Err(ItError::Denied("denied".to_owned())));
    }

    fn assignment_body() -> String {
        serde_json::json!({
            "data": {
                "assignments": [
                    {"id": "as-1", "user_id": "u-1", "role": "role-admin", "modules_json": "SECRET_MODULES", "company_id": "co-1", "branch_id": "br-1", "valid_from": 10, "valid_until": 99000, "revoked_at": null, "version": 3, "scope_kind": "branch", "scope_node_id": "node-1", "source": "directory", "identity_status": "active", "login_policy": "directory", "person_id": "p-1", "connection_id": "conn-1", "group_name": "Ops directory", "directory_enabled": true, "connection_status": "connected", "active": true},
                    {"id": "as-2", "user_id": "u-2", "role": "role-viewer", "modules_json": "SECRET_MODULES", "company_id": "co-1", "branch_id": null, "valid_from": 10, "valid_until": 99000, "revoked_at": 55, "version": 2, "scope_kind": "holding", "scope_node_id": null, "source": "manual", "identity_status": "suspended", "login_policy": "local", "person_id": null, "connection_id": null, "group_name": null, "directory_enabled": null, "connection_status": null, "active": false}
                ]
            }
        })
        .to_string()
    }

    #[test]
    fn assignment_row_parses_full_wire() {
        let rec = rec_at(200, &assignment_body(), "");
        let port = http(rec.clone());
        let page = run(port.list_assignments()).expect("assignments page");
        assert_eq!(page.items.len(), 2);
        let first = &page.items[0];
        assert_eq!(first.company_id, "co-1");
        assert_eq!(first.branch_id.as_deref(), Some("br-1"));
        assert_eq!(first.scope_node_id.as_deref(), Some("node-1"));
        assert_eq!(first.valid_from, 10);
        assert_eq!(first.valid_until, 99000);
        assert_eq!(first.revoked_at, None);
        assert_eq!(first.person_id.as_deref(), Some("p-1"));
        assert_eq!(first.connection_id.as_deref(), Some("conn-1"));
        assert_eq!(first.identity_status.as_deref(), Some("active"));
        assert_eq!(first.login_policy.as_deref(), Some("directory"));
        assert_eq!(first.group_name.as_deref(), Some("Ops directory"));
        assert_eq!(first.connection_status.as_deref(), Some("connected"));
        assert_eq!(first.directory_enabled, Some(true));
        let second = run(port.get_assignment("as-2"))
            .expect("assignment read")
            .expect("some assignment");
        assert_eq!(second.revoked_at, Some(55));
        assert_eq!(second.branch_id, None);
        assert_eq!(second.person_id, None);
        assert_eq!(second.directory_enabled, None);
        assert!(!format!("{page:?}").contains("SECRET_MODULES"));
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
        );
    }

    #[test]
    fn revoke_assignment_rejects_revoked_row_without_sending() {
        let receipt = r#"{"data":{"id":"as-2","status":"revoked","version":3}}"#;
        let rec = Rec::new("", receipt);
        let port = http(rec.clone());
        let revoked = Assignment {
            id: "as-2".to_owned(),
            user_id: "u-2".to_owned(),
            role: "role-viewer".to_owned(),
            scope_kind: "holding".to_owned(),
            source: "manual".to_owned(),
            version: 2,
            active: false,
            company_id: "co-1".to_owned(),
            branch_id: None,
            scope_node_id: None,
            valid_from: 10,
            valid_until: 99000,
            revoked_at: Some(55),
            person_id: None,
            connection_id: None,
            identity_status: Some("suspended".to_owned()),
            login_policy: Some("local".to_owned()),
            group_name: None,
            connection_status: None,
            directory_enabled: None,
        };
        assert_eq!(
            run(port.revoke_assignment(&revoked, "Left the company", "valid-key-123")),
            Err(ItError::Invalid(
                "assignment is already revoked; reload the assignment".to_owned()
            ))
        );
        assert_eq!(rec.calls().len(), 0);
    }

    #[test]
    fn mutation_server_error_is_uncertain_and_read_stays_unavailable() {
        let assign = Assignment {
            id: "as-1".to_owned(),
            user_id: "u-1".to_owned(),
            role: "role-admin".to_owned(),
            scope_kind: "company".to_owned(),
            source: "manual".to_owned(),
            version: 3,
            active: true,
            company_id: "co-1".to_owned(),
            branch_id: None,
            scope_node_id: None,
            valid_from: 10,
            valid_until: 20,
            revoked_at: None,
            person_id: None,
            connection_id: None,
            identity_status: Some("active".to_owned()),
            login_policy: Some("local".to_owned()),
            group_name: None,
            connection_status: None,
            directory_enabled: None,
        };
        let key = revoke_key(&assign, "Left the company");
        let rec = rec_at(
            503,
            "",
            r#"{"error":{"code":"UPSTREAM","message":"boom"}}"#,
        );
        let port = http(rec.clone());
        assert!(matches!(
            run(port.revoke_assignment(&assign, "Left the company", &key)),
            Err(ItError::Uncertain(_))
        ));
        assert_eq!(rec.calls().len(), 1);
        let sent = rec.post_headers.lock().expect("log lock").clone();
        assert_eq!(
            sent[0]
                .iter()
                .find(|(name, _)| name == "idempotency-key")
                .map(|(_, value)| value.clone()),
            Some(key)
        );
        let rec = rec_at(500, "", r#"{"error":{"message":"boom"}}"#);
        let port = http(rec.clone());
        assert!(matches!(
            run(port.apply_access_change(
                "123e4567-e89b-42d3-a456-426614174000",
                "it-access-apply-key-1"
            )),
            Err(ItError::Uncertain(_))
        ));
        assert_eq!(rec.calls().len(), 1);
        let change = serde_json::json!({"operation": "account", "name": "Ada Person", "email": "ada@example.test", "reason": "New starter"});
        let rec = rec_at(503, "", r#"{"error":{"message":"boom"}}"#);
        let port = http(rec.clone());
        assert!(matches!(
            run(port.preview_access_change(&change)),
            Err(ItError::Uncertain(_))
        ));
        assert_eq!(rec.calls().len(), 1);
        let rec = rec_at(503, "", r#"{"error":{"message":"boom"}}"#);
        let port = http(rec);
        assert!(matches!(
            run(port.get_agent_record(AgentKind::Invocation, "inv-1")),
            Err(ItError::Unavailable(_))
        ));
    }

    #[test]
    fn preview_ack_with_unreadable_receipt_is_uncertain() {
        let change = serde_json::json!({"operation": "account", "name": "Ada Person", "email": "ada@example.test", "reason": "New starter"});
        for body in ["not json", "{\"data\":{}}", "{\"data\":{\"token\":\"short\"}}"] {
            let rec = rec_at(200, "", body);
            let port = http(rec.clone());
            assert!(
                matches!(
                    run(port.preview_access_change(&change)),
                    Err(ItError::Uncertain(_))
                ),
                "unreadable preview ack accepted: {body}"
            );
            assert_eq!(rec.calls().len(), 1);
        }
    }

    #[test]
    fn apply_receipt_must_confirm_operation_and_result_ids() {
        let token = "123e4567-e89b-42d3-a456-426614174000";
        let key = "it-access-apply-key-1";
        let partial = [
            r#"{"data":{"id":"subj-1"}}"#,
            r#"{"data":{"id":"subj-1","subjectId":"subj-1","change":{"operation":"grant","subjectId":"subj-1"}}}"#,
            r#"{"data":{"id":"subj-1","subjectId":"subj-1","assignmentId":"asg-9","change":{"operation":"invite","subjectId":"subj-1"}}}"#,
            r#"{"data":{"id":"subj-1","subjectId":"other-1","assignmentId":"asg-9","change":{"operation":"grant","subjectId":"subj-1"}}}"#,
            r#"{"data":{"id":"asg-1","assignmentId":"asg-9","change":{"operation":"revoke","assignmentId":"asg-1"}}}"#,
            r#"{"data":{"id":"custom_read","change":{"operation":"role"}}}"#,
            r#"{"data":{"id":"custom_other","change":{"operation":"role","id":"custom_read","expectedVersion":2,"name":"Support reader","permissions":["module.collaboration.read"],"scopes":["holding"],"reason":"Cover team inbox"}}}"#,
            r#"{"data":{"id":"reader","change":{"operation":"role","id":"reader","expectedVersion":2,"name":"Support reader","permissions":["module.collaboration.read"],"scopes":["holding"],"reason":"Cover team inbox"}}}"#,
            r#"{"data":{"id":"custom_read","change":{"operation":"role","id":"custom_read","expectedVersion":2,"name":"Support reader","permissions":[],"scopes":["holding"],"reason":"Cover team inbox"}}}"#,
            r#"{"data":{"id":"custom_read","change":{"operation":"role","id":"custom_read","expectedVersion":2,"name":"Support reader","permissions":["module.collaboration.read"],"scopes":["everywhere"],"reason":"Cover team inbox"}}}"#,
            r#"{"data":{"id":"custom_read","change":{"operation":"role","id":"custom_read","expectedVersion":2,"name":"Support reader","permissions":["company.owner"],"scopes":["holding"],"reason":"Cover team inbox"}}}"#,
            r#"{"data":{"id":"custom_new","change":{"operation":"role","id":null,"expectedVersion":2,"name":"Support reader","permissions":["module.collaboration.read"],"scopes":["holding"],"reason":"Cover team inbox"}}}"#,
        ];
        for body in partial {
            let port = http(rec_at(200, "", body));
            assert!(
                matches!(
                    run(port.apply_access_change(token, key)),
                    Err(ItError::Uncertain(_))
                ),
                "partial receipt accepted: {body}"
            );
        }
        let grant = r#"{"data":{"id":"subj-1","subjectId":"subj-1","assignmentId":"asg-9","change":{"operation":"grant","subjectId":"subj-1"}}}"#;
        let port = http(rec_at(200, "", grant));
        let receipt = run(port.apply_access_change(token, key)).expect("grant apply");
        assert_eq!(receipt.id, "subj-1");
        assert_eq!(receipt.assignment_id.as_deref(), Some("asg-9"));
        let invite = r#"{"data":{"id":"subj-1","subjectId":"subj-1","assignmentId":"asg-9","invitationId":"inv-1","change":{"operation":"invite","subjectId":"subj-1"}}}"#;
        let port = http(rec_at(200, "", invite));
        let receipt = run(port.apply_access_change(token, key)).expect("invite apply");
        assert_eq!(receipt.invitation_id.as_deref(), Some("inv-1"));
        let edit = r#"{"data":{"id":"custom_read","change":{"operation":"role","id":"custom_read","expectedVersion":2,"name":"Support reader","permissions":["module.collaboration.read"],"scopes":["holding"],"reason":"Cover team inbox"}}}"#;
        let port = http(rec_at(200, "", edit));
        let receipt = run(port.apply_access_change(token, key)).expect("role edit apply");
        assert_eq!(receipt.id, "custom_read");
        let create = r#"{"data":{"id":"custom_new","change":{"operation":"role","id":null,"expectedVersion":0,"name":"Support reader","permissions":["module.collaboration.read"],"scopes":["holding"],"reason":"Cover team inbox"}}}"#;
        let port = http(rec_at(200, "", create));
        let receipt = run(port.apply_access_change(token, key)).expect("role create apply");
        assert_eq!(receipt.id, "custom_new");
    }

    fn origins(sent: &[(String, String)]) -> Vec<&str> {
        sent.iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("origin"))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    #[test]
    fn direct_post_sends_only_configured_origin() {
        let post_body = serde_json::json!({
            "data": {"row": {"id": "inv-1", "turn_id": "turn-1", "outcome": "failed", "user_id": "u-1"}}
        })
        .to_string();
        let rec = Rec::new(&workspace_body(), &post_body);
        let port = HttpItPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("Origin".to_owned(), "https://stale.example.test".to_owned())],
            rec.clone(),
        )
        .with_origin("https://acme.example.test");
        run(port.get_agent_record(AgentKind::Invocation, "inv-1"))
            .expect("record")
            .expect("some record");
        let sent = rec.post_headers.lock().expect("log lock").clone();
        assert_eq!(sent.len(), 1);
        assert_eq!(origins(&sent[0]), vec!["https://acme.example.test"]);
    }

    #[test]
    fn readiness_rollout_sends_forwarded_origin() {
        let rec = Rec::new("", r#"{"data":{"id":"pms","state":"pilot","version":3}}"#);
        let port = HttpItPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("origin".to_owned(), "https://stale.example.test".to_owned())],
            rec.clone(),
        )
        .with_origin("https://acme.example.test");
        let feature = Feature {
            id: "pms".to_owned(),
            name: "PMS".to_owned(),
            state: "Pilot".to_owned(),
            delivery: "partial".to_owned(),
            rollout: "off".to_owned(),
            version: 2,
            setup_ready: true,
            setup_checked: true,
            production_accepted: false,
            business_accepted: false,
            permitted: true,
            environment: "development".to_owned(),
            reason: None,
            changed_at: None,
        };
        let receipt = run(port.set_pilot_rollout(
            &feature,
            "pilot",
            "Hotel pilot starts",
            "test-key-123",
        ))
        .expect("rollout");
        assert_eq!(receipt.version, 3);
        let sent = rec.post_headers.lock().expect("log lock").clone();
        assert_eq!(sent.len(), 1);
        assert_eq!(origins(&sent[0]), vec!["https://acme.example.test"]);
    }

    #[test]
    fn delegated_ai_test_sends_only_configured_origin() {
        let rec = Rec::new(
            "",
            r#"{"data":{"id":"ai-1","version":5,"textVerified":true,"imageVerified":false,"error":null}}"#,
        );
        let port = HttpItPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("Origin".to_owned(), "https://stale.example.test".to_owned())],
            rec.clone(),
        )
        .with_origin("https://acme.example.test");
        let receipt = run(port.ai_test("ai-1", 4, "test-key-123")).expect("ai test");
        assert!(receipt.text_verified);
        let sent = rec.post_headers.lock().expect("log lock").clone();
        assert_eq!(sent.len(), 1);
        assert_eq!(origins(&sent[0]), vec!["https://acme.example.test"]);
    }

    #[test]
    fn delegated_save_without_configured_origin_sends_none() {
        let rec = Rec::new("", r#"{"data":{"saved":true}}"#);
        let port = HttpItPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("origin".to_owned(), "https://stale.example.test".to_owned())],
            rec.clone(),
        );
        let input = PushPreferenceInput {
            work: true,
            mention: false,
            system: false,
            calendar: false,
            notice: false,
            quiet_start: None,
            quiet_end: None,
        };
        run(port.save_notification_preferences(&input, "test-key-123")).expect("save");
        let sent = rec.post_headers.lock().expect("log lock").clone();
        assert_eq!(sent.len(), 1);
        assert!(origins(&sent[0]).is_empty());
    }
}

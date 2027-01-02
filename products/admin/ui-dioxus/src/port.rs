use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use erpx_client::legal_wire::scoped_headers;
use erpx_client::wire::{
    data_envelope, error_code, error_message, escape, public_headers, valid_command_key,
};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub id: String,
    pub session_id: String,
    pub turn_id: String,
    pub company_id: String,
    pub user_id: String,
    pub agent_version_id: Option<String>,
    pub question_digest: String,
    pub sources_digest: String,
    pub outcome: String,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub error: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub conversation_key: String,
    pub generation: i64,
    pub created_at: i64,
    pub status: String,
    pub expires_at: i64,
    pub legal_hold: bool,
    pub hold_reason: Option<String>,
    pub version: i64,
    pub last_used_at: i64,
    pub updated_at: i64,
    pub effective_status: String,
}

pub const INVOCATION_LIMIT: usize = 50;
pub const SESSION_LIMIT: usize = 100;

pub const AUTOMATION_CROSS_COMPANY_MANAGE: &str = "automation.cross_company.manage";
pub const AUTOMATION_MANAGE_MODULE: &str = "identity_access";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub ai_read: bool,
    pub iam_read: bool,
    pub ai_manage: bool,
    pub iam_manage: bool,
    pub directory_apply: bool,
    pub directory_manage: bool,
    pub iam_roles_manage: bool,
    pub iam_review: bool,
    pub iam_self: bool,
    pub manage_erpx_access: bool,
    pub automation_cross_company_manage: bool,
    pub modules: Vec<String>,
    pub scope_kind: Option<String>,
    pub deployment_edition: Option<String>,
    pub role: Option<String>,
}

impl Access {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn can_ai_manage(&self) -> bool {
        self.ai_manage
    }

    pub fn can_iam_manage(&self) -> bool {
        self.iam_manage
    }

    pub fn can_iam_roles_manage(&self) -> bool {
        self.iam_roles_manage
    }

    pub fn can_iam_review(&self) -> bool {
        self.iam_review
    }

    pub fn can_directory_apply(&self) -> bool {
        self.directory_apply
    }

    pub fn can_automation_cross_company_manage(&self) -> bool {
        self.automation_cross_company_manage
            && self
                .modules
                .iter()
                .any(|module| module == AUTOMATION_MANAGE_MODULE)
    }

    pub fn is_holding_owner(&self) -> bool {
        self.role.as_deref() == Some("holding_owner")
    }

    pub fn can_invite(&self) -> bool {
        self.is_holding_owner()
    }

    pub fn can_usage_read(&self) -> bool {
        matches!(
            self.role.as_deref(),
            Some("platform_admin") | Some("platform_auditor")
        )
    }

    pub fn can_platform_iam_manage(&self) -> bool {
        self.role.as_deref() == Some("platform_admin")
    }

    pub fn can_operations_read(&self) -> bool {
        matches!(
            self.role.as_deref(),
            Some("platform_admin") | Some("platform_auditor")
        )
    }

    pub fn can_operations_manage(&self) -> bool {
        self.role.as_deref() == Some("platform_admin")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionAction {
    Hold,
    ReleaseHold,
    Expire,
}

impl SessionAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hold => "hold",
            Self::ReleaseHold => "release-hold",
            Self::Expire => "expire",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "hold" => Some(Self::Hold),
            "release-hold" => Some(Self::ReleaseHold),
            "expire" => Some(Self::Expire),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionChange {
    pub id: String,
    pub version: i64,
    pub action: SessionAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pool {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub status: String,
    pub created_by: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    pub id: String,
    pub company_id: String,
    pub agent_version_id: String,
    pub version_number: i64,
    pub agent_name: String,
    pub pool_id: Option<String>,
    pub user_id: Option<String>,
    pub scope_path: String,
    pub status: String,
    pub created_by: String,
    pub revoked_by: Option<String>,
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
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub purpose: String,
    pub status: String,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GovernanceWorkspace {
    pub agents: Vec<Agent>,
    pub pools: Vec<Pool>,
    pub assignments: Vec<Assignment>,
    pub versions: Vec<AgentVersion>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamAssignment {
    pub id: String,
    pub user_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub valid_from: i64,
    pub valid_until: i64,
    pub revoked_at: Option<i64>,
    pub version: i64,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub source: String,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamRole {
    pub id: String,
    pub name: String,
    pub status: String,
    pub revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamWorkspace {
    pub assignments: Vec<IamAssignment>,
    pub roles: Vec<IamRole>,
    pub groups: Vec<IamGroup>,
    pub evaluated_at: i64,
    pub current_assignment_id: String,
    pub current_user_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IamRoute {
    Connections,
    Groups,
    Matrix,
    MyAccess,
    Overview,
    Reviews,
    Roles,
    Users,
}

impl IamRoute {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "connections" => Some(Self::Connections),
            "groups" => Some(Self::Groups),
            "matrix" => Some(Self::Matrix),
            "my-access" => Some(Self::MyAccess),
            "overview" => Some(Self::Overview),
            "reviews" => Some(Self::Reviews),
            "roles" => Some(Self::Roles),
            "users" => Some(Self::Users),
            _ => None,
        }
    }

    pub fn route(section: Option<&str>) -> Option<Self> {
        match section {
            None => Some(Self::Overview),
            Some(value) => Self::parse(value),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connections => "connections",
            Self::Groups => "groups",
            Self::Matrix => "matrix",
            Self::MyAccess => "my-access",
            Self::Overview => "overview",
            Self::Reviews => "reviews",
            Self::Roles => "roles",
            Self::Users => "users",
        }
    }

    pub fn permitted(self, access: &Access) -> bool {
        access.manage_erpx_access
            && if self == Self::MyAccess {
                access.iam_self
            } else {
                access.iam_read
            }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamRecord {
    pub section: IamRoute,
    pub company_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub current_assignment_id: String,
    pub current_user_id: String,
    pub assignment_ids: Vec<String>,
    pub role_ids: Vec<String>,
    pub group_ids: Vec<String>,
}

pub fn iam_record(
    workspace: &IamWorkspace,
    access: &Access,
    section: Option<&str>,
) -> Result<IamRecord, AdminError> {
    let section = IamRoute::route(section).ok_or(AdminError::NotFound)?;
    if !section.permitted(access) {
        return Err(AdminError::Forbidden);
    }
    company_check(
        None,
        workspace.assignments.iter().map(|row| row.company_id.as_str()),
        "company mismatch in iam assignment workspace",
    )?;
    let company_id = workspace
        .assignments
        .first()
        .map(|row| row.company_id.clone())
        .filter(|company_id| !company_id.is_empty())
        .ok_or_else(|| {
            AdminError::Unavailable("company mismatch in iam assignment workspace".into())
        })?;
    company_check(
        Some(&company_id),
        workspace.groups.iter().map(|row| row.company_id.as_str()),
        "company mismatch in iam group workspace",
    )?;
    let mut seen = std::collections::HashSet::new();
    if workspace
        .groups
        .iter()
        .any(|row| row.id.is_empty() || !seen.insert(row.id.as_str()))
    {
        return Err(AdminError::Unavailable(
            "malformed iam group workspace".into(),
        ));
    }
    let assignment_ids = workspace
        .assignments
        .iter()
        .filter(|row| section != IamRoute::MyAccess || row.user_id == workspace.current_user_id)
        .map(|row| row.id.clone())
        .collect::<Vec<String>>();
    Ok(IamRecord {
        section,
        company_id,
        scope_kind: workspace.scope_kind.clone(),
        scope_node_id: workspace.scope_node_id.clone(),
        current_assignment_id: workspace.current_assignment_id.clone(),
        current_user_id: workspace.current_user_id.clone(),
        assignment_ids,
        role_ids: workspace.roles.iter().map(|row| row.id.clone()).collect(),
        group_ids: workspace.groups.iter().map(|row| row.id.clone()).collect(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamAssignmentRecord {
    pub assignment: IamAssignment,
    pub company_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
}

pub fn iam_assignment_record(
    workspace: &IamWorkspace,
    access: &Access,
    id: &str,
    section: &str,
) -> Result<IamAssignmentRecord, AdminError> {
    if section != "overview" {
        return Err(AdminError::NotFound);
    }
    if !access.iam_read {
        return Err(AdminError::Forbidden);
    }
    if id.is_empty() {
        return Err(AdminError::NotFound);
    }
    company_check(
        None,
        workspace.assignments.iter().map(|row| row.company_id.as_str()),
        "company mismatch in iam assignment workspace",
    )?;
    let row = workspace
        .assignments
        .iter()
        .find(|row| row.id == id)
        .ok_or(AdminError::NotFound)?;
    if row.company_id.is_empty() {
        return Err(AdminError::Unavailable(
            "company mismatch in iam assignment workspace".into(),
        ));
    }
    Ok(IamAssignmentRecord {
        assignment: row.clone(),
        company_id: row.company_id.clone(),
        scope_kind: workspace.scope_kind.clone(),
        scope_node_id: workspace.scope_node_id.clone(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamGroup {
    pub id: String,
    pub connection_id: String,
    pub external_id: String,
    pub name: String,
    pub company_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamGroupRecord {
    pub group: IamGroup,
    pub company_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
}

pub fn iam_group_record(
    groups: &[IamGroup],
    access: &Access,
    scope_kind: &str,
    scope_node_id: Option<&str>,
    id: &str,
    section: &str,
) -> Result<IamGroupRecord, AdminError> {
    if section != "overview" {
        return Err(AdminError::NotFound);
    }
    let directory_scope = !matches!(scope_kind, "branch" | "department");
    if !(access.can_iam_manage() || (access.directory_manage && directory_scope)) {
        return Err(AdminError::Forbidden);
    }
    if id.is_empty() {
        return Err(AdminError::NotFound);
    }
    company_check(
        None,
        groups.iter().map(|row| row.company_id.as_str()),
        "company mismatch in iam group workspace",
    )?;
    let row = groups
        .iter()
        .find(|row| row.id == id)
        .ok_or(AdminError::NotFound)?;
    if row.company_id.is_empty() {
        return Err(AdminError::Unavailable(
            "company mismatch in iam group workspace".into(),
        ));
    }
    Ok(IamGroupRecord {
        group: row.clone(),
        company_id: row.company_id.clone(),
        scope_kind: scope_kind.to_owned(),
        scope_node_id: scope_node_id.map(str::to_owned),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamChange {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub const IAM_LIMIT: usize = 1000;
pub const IAM_GROUP_LIMIT: usize = 10_000;
pub const IAM_REASON_LIMIT: usize = 1000;
pub const IAM_VERSION_LIMIT: i64 = 1_000_000_000;
pub const IAM_USER_SESSIONS_LIMIT: i64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IamUserAction {
    Suspend,
    Restore,
    RevokeSessions,
}

impl IamUserAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Suspend => "suspend",
            Self::Restore => "restore",
            Self::RevokeSessions => "sessions",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "suspend" => Some(Self::Suspend),
            "restore" => Some(Self::Restore),
            "sessions" => Some(Self::RevokeSessions),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IamUserChange {
    Suspended { user_id: String },
    RestoreProposed { user_id: String, review_id: String },
    SessionsRevoked { user_id: String, revoked: i64 },
}

impl IamUserChange {
    pub fn user_id(&self) -> &str {
        match self {
            Self::Suspended { user_id }
            | Self::RestoreProposed { user_id, .. }
            | Self::SessionsRevoked { user_id, .. } => user_id,
        }
    }

    pub fn action(&self) -> IamUserAction {
        match self {
            Self::Suspended { .. } => IamUserAction::Suspend,
            Self::RestoreProposed { .. } => IamUserAction::Restore,
            Self::SessionsRevoked { .. } => IamUserAction::RevokeSessions,
        }
    }
}

pub const IAM_ROLE_NAME_LIMIT: usize = 100;
pub const IAM_ROLE_PERMISSION_LIMIT: usize = 1000;
pub const IAM_ROLE_ID_LIMIT: usize = 180;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamRoleDraft {
    pub id: Option<String>,
    pub name: String,
    pub expected_version: i64,
    pub permissions: Vec<String>,
    pub grantable_permissions: Vec<String>,
    pub scopes: Vec<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamRoleSaveReceipt {
    pub review_id: String,
    pub role_id: String,
    pub revision: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IamReviewDecision {
    Approve,
    Reject,
}

impl IamReviewDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Reject => "reject",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            Self::Approve => "approved",
            Self::Reject => "rejected",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "approve" => Some(Self::Approve),
            "reject" => Some(Self::Reject),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamReviewDraft {
    pub expected_version: i64,
    pub decision: IamReviewDecision,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamReviewReceipt {
    pub id: String,
    pub status: String,
}

pub const INVITATION_LIMIT: usize = 100;
pub const INVITATION_ID_LIMIT: usize = 200;
pub const INVITE_ROLES: [&str; 36] = [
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountInvitation {
    pub id: String,
    pub person_id: String,
    pub email: String,
    pub status: String,
    pub expires_at: i64,
    pub delivery_state: Option<String>,
    pub attempts: Option<i64>,
    pub error: Option<String>,
    pub sent_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteDraft {
    pub role: String,
    pub scope: String,
    pub expires_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteReceipt {
    pub invitation_id: String,
    pub review_id: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitationReceipt {
    pub invitation_id: String,
    pub status: String,
}

pub const TECH_LIMIT: usize = 500;
pub const TECH_OPERATION_LIMIT: usize = 200;
pub const TECH_ID_LIMIT: usize = 180;
pub const TECH_ENGAGEMENT_LIMIT: usize = 100;
pub const TECH_EXCLUDE_LIMIT: usize = 100;
pub const TECH_EXCLUDE_CHARS: usize = 500;
pub const TECH_REVOKE_LIMIT: usize = 100;
pub const TECH_REASON_LIMIT: usize = 1000;
pub const TECH_VERSION_LIMIT: i64 = 1_000_000_000;
pub const TECH_FIELD_CHANGE_LIMIT: usize = 100;
pub const TECH_FIELD_VALUE_LIMIT: usize = 2000;
pub const TECH_FIELD_NAME_LIMIT: usize = 500;
pub const TECH_ORG_ROW_LIMIT: usize = 4000;
pub const TECH_ORG_LEVEL_LIMIT: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TechnologyApplication {
    pub id: String,
    pub company_id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub position_id: Option<String>,
    pub package_id: String,
    pub package_revision: i64,
    pub source_kind: String,
    pub valid_from: i64,
    pub valid_until: i64,
    pub ended_at: Option<i64>,
    pub created_at: i64,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TechnologyOperation {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub reviews_pending: i64,
}

impl TechnologyOperation {
    pub fn resumable(&self) -> bool {
        matches!(self.status.as_str(), "retry" | "blocked")
            && matches!(
                self.last_error.as_deref(),
                Some("FRESH_MFA_REQUIRED") | Some("PROVISIONING_RETRY_REQUIRED")
            )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TechnologyWorkspace {
    pub applications: Vec<TechnologyApplication>,
    pub operations: Vec<TechnologyOperation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryWorkStep {
    pub index: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryWorkJob {
    pub id: String,
    pub connection_id: String,
    pub status: String,
    pub version: i64,
    pub action_kind: String,
    pub reason: String,
    pub last_error: Option<String>,
    pub review_id: Option<String>,
    pub approval_mode: Option<String>,
    pub created_at: i64,
    pub steps: Vec<DirectoryWorkStep>,
}

impl DirectoryWorkJob {
    pub fn resumable(&self, can_apply: bool) -> bool {
        can_apply
            && self.approval_mode.as_deref() == Some("direct")
            && (self.status == "retry"
                || (self.status == "blocked"
                    && self.last_error.as_deref() == Some("FRESH_MFA_REQUIRED")))
    }

    pub fn cancellable(&self, can_manage: bool) -> bool {
        can_manage && matches!(self.status.as_str(), "pending_review" | "queued" | "blocked")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryWork {
    pub jobs: Vec<DirectoryWorkJob>,
    pub can_apply: bool,
    pub can_manage: bool,
    pub can_review: bool,
}

pub const ADMIN_ENTRY_LIMIT: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminEntryChoice {
    pub key: String,
    pub label: String,
    pub holding: String,
    pub company: String,
    pub workspace: String,
    pub holding_slug: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub company_id: String,
    pub management: bool,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleOption {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub label: String,
    pub role: String,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleChoices {
    pub company_id: String,
    pub revision: i64,
    pub selected_id: Option<String>,
    pub selected_version: Option<i64>,
    pub valid: bool,
    pub options: Vec<WorkRoleOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleSelected {
    pub assignment_id: String,
    pub revision: i64,
    pub href: String,
    pub company_id: String,
}

fn work_role_id_ok(value: &str) -> bool {
    text(value, 128)
}

fn work_role_href_ok(value: &str) -> bool {
    !value.is_empty()
        && value.starts_with('/')
        && !value.starts_with("//")
        && value.chars().all(|ch| ch != ' ' && !ch.is_control())
}

fn work_role_pct_decode(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let part = segment.get(index + 1..index + 3)?;
            decoded.push(u8::from_str_radix(part, 16).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

fn work_role_admin_href_ok(href: &str) -> bool {
    let path = href.split(['?', '#']).next().unwrap_or_default();
    let lower = path.to_ascii_lowercase();
    if path.is_empty()
        || path.contains('\\')
        || path.chars().any(|ch| (ch as u32) <= 0x20 || ch == '\u{7f}')
        || lower.contains("%2f")
        || lower.contains("%5c")
        || (0..32).any(|byte| lower.contains(&format!("%{byte:02x}")))
    {
        return false;
    }
    let mut segments = Vec::new();
    for raw in path.split('/').filter(|part| !part.is_empty()) {
        let Some(decoded) = work_role_pct_decode(raw) else {
            return false;
        };
        if decoded == "."
            || decoded == ".."
            || decoded
                .chars()
                .any(|ch| matches!(ch, '/' | '\\') || (ch as u32) <= 0x1f || ch == '\u{7f}')
        {
            return false;
        }
        segments.push(decoded);
    }
    if segments.first().map(String::as_str) != Some("holdings") {
        return false;
    }
    let slug = segments.get(1).map(String::as_str).unwrap_or_default();
    let rest = segments.get(2..).unwrap_or(&[]);
    let (dest, scoped) = if rest.first().map(String::as_str) == Some("branches")
        && rest.get(1).is_some()
    {
        if rest.get(2).map(String::as_str) == Some("departments") && rest.get(3).is_some() {
            (&rest[4..], true)
        } else {
            (&rest[2..], true)
        }
    } else if rest.first().map(String::as_str) == Some("departments") && rest.get(1).is_some() {
        (&rest[2..], true)
    } else {
        (rest, false)
    };
    match dest.first().map(String::as_str) {
        Some("administration") => true,
        Some("erpx-management") => !scoped && slug == "erpx",
        _ => false,
    }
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
                && (1..=9_007_199_254_740_991).contains(&option.assignment_version)
                && !option.label.trim().is_empty()
                && work_role_href_ok(&option.href)
                && work_role_admin_href_ok(&option.href)
        })
        .cloned()
        .collect()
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

fn work_role_select_ok(
    company_id: &str,
    assignment_id: &str,
    assignment_version: i64,
    revision: i64,
) -> bool {
    work_role_id_ok(company_id)
        && work_role_id_ok(assignment_id)
        && (1..=9_007_199_254_740_991).contains(&assignment_version)
        && (0..9_007_199_254_740_991).contains(&revision)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TechnologyOrganizationPerson {
    pub person_id: String,
    pub user_id: Option<String>,
    pub legal_name: String,
    pub email: Option<String>,
    pub engagement_id: String,
    pub engagement_version: i64,
    pub person_version: i64,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub position_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub level_id: Option<String>,
    pub level_number: Option<i64>,
    pub level_name: Option<String>,
    pub status: String,
    pub person_status: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub job_title: String,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TechnologyOrganizationPosition {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub title: String,
    pub level_id: String,
    pub level_number: i64,
    pub reports_to_position_id: Option<String>,
    pub requirements: Option<String>,
    pub is_ceo: bool,
    pub roster_required: bool,
    pub active: bool,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TechnologyOrganizationNode {
    pub id: String,
    pub kind: String,
    pub slug: String,
    pub display_name: String,
    pub branch_id: Option<String>,
    pub status: String,
    pub hierarchy_revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TechnologyOrganizationLevel {
    pub id: String,
    pub name: String,
    pub level_number: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TechnologyOrganizationWorkspace {
    pub company_id: String,
    pub actor_id: String,
    pub can_manage: bool,
    pub can_move_people: bool,
    pub people: Vec<TechnologyOrganizationPerson>,
    pub positions: Vec<TechnologyOrganizationPosition>,
    pub nodes: Vec<TechnologyOrganizationNode>,
    pub levels: Vec<TechnologyOrganizationLevel>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanySection {
    Policies,
    Directory,
    Delivery,
}

impl CompanySection {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "policies" => Some(Self::Policies),
            "directory" => Some(Self::Directory),
            "delivery" => Some(Self::Delivery),
            _ => None,
        }
    }

    pub fn route(section: Option<&str>) -> Option<Self> {
        match section {
            None => Some(Self::Policies),
            Some(value) => Self::parse(value),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Policies => "policies",
            Self::Directory => "directory",
            Self::Delivery => "delivery",
        }
    }

    pub fn screen_section(self) -> &'static str {
        match self {
            Self::Policies => "policies",
            Self::Directory => "directory",
            Self::Delivery => "operations",
        }
    }

    pub fn permitted(self, access: &Access) -> bool {
        self != Self::Directory || access.iam_read
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanyRecord {
    pub id: String,
    pub company_id: String,
    pub slug: String,
    pub display_name: String,
    pub status: String,
    pub hierarchy_revision: i64,
    pub section: CompanySection,
}

pub fn company_record(
    workspace: &TechnologyOrganizationWorkspace,
    access: &Access,
    company_id: &str,
    section: Option<&str>,
) -> Result<CompanyRecord, AdminError> {
    let section = CompanySection::route(section).ok_or(AdminError::NotFound)?;
    if company_id.is_empty() || company_id != workspace.company_id {
        return Err(AdminError::NotFound);
    }
    if !section.permitted(access) {
        return Err(AdminError::Forbidden);
    }
    let node = workspace
        .nodes
        .iter()
        .find(|row| row.id == company_id && row.kind == "company")
        .ok_or(AdminError::NotFound)?;
    Ok(CompanyRecord {
        id: node.id.clone(),
        company_id: workspace.company_id.clone(),
        slug: node.slug.clone(),
        display_name: node.display_name.clone(),
        status: node.status.clone(),
        hierarchy_revision: node.hierarchy_revision,
        section,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchRecord {
    pub id: String,
    pub company_id: String,
    pub slug: String,
    pub display_name: String,
    pub status: String,
    pub hierarchy_revision: i64,
    pub section: CompanySection,
}

pub fn branch_record(
    workspace: &TechnologyOrganizationWorkspace,
    access: &Access,
    branch_id: &str,
    section: Option<&str>,
) -> Result<BranchRecord, AdminError> {
    let section = CompanySection::route(section).ok_or(AdminError::NotFound)?;
    if branch_id.is_empty() {
        return Err(AdminError::NotFound);
    }
    if !section.permitted(access) {
        return Err(AdminError::Forbidden);
    }
    let node = workspace
        .nodes
        .iter()
        .find(|row| row.id == branch_id && row.kind == "branch")
        .ok_or(AdminError::NotFound)?;
    Ok(BranchRecord {
        id: node.id.clone(),
        company_id: workspace.company_id.clone(),
        slug: node.slug.clone(),
        display_name: node.display_name.clone(),
        status: node.status.clone(),
        hierarchy_revision: node.hierarchy_revision,
        section,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnassignedRecord {
    pub person: TechnologyOrganizationPerson,
    pub section: CompanySection,
}

pub fn unassigned_record(
    workspace: &TechnologyOrganizationWorkspace,
    access: &Access,
    person_id: &str,
    section: Option<&str>,
) -> Result<UnassignedRecord, AdminError> {
    let section = CompanySection::route(section).ok_or(AdminError::NotFound)?;
    if person_id.is_empty() {
        return Err(AdminError::NotFound);
    }
    let mut rows = workspace
        .people
        .iter()
        .filter(|row| row.person_id == person_id && row.status != "ended")
        .filter(|row| {
            row.position_id.as_deref().is_none()
                || !workspace
                    .positions
                    .iter()
                    .any(|position| position.active && Some(position.id.as_str()) == row.position_id.as_deref())
        });
    let first = rows.next().ok_or(AdminError::NotFound)?;
    if first.company_id != workspace.company_id {
        return Err(AdminError::NotFound);
    }
    if !section.permitted(access) {
        return Err(AdminError::Forbidden);
    }
    if rows.next().is_some() {
        return Err(AdminError::Unavailable(
            "multiple engagements for person".into(),
        ));
    }
    Ok(UnassignedRecord {
        person: first.clone(),
        section,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonRecord {
    pub person: TechnologyOrganizationPerson,
    pub section: CompanySection,
}

pub fn person_record(
    workspace: &TechnologyOrganizationWorkspace,
    access: &Access,
    person_id: &str,
    section: Option<&str>,
) -> Result<PersonRecord, AdminError> {
    let section = CompanySection::route(section).ok_or(AdminError::NotFound)?;
    if person_id.is_empty() {
        return Err(AdminError::NotFound);
    }
    let mut rows = workspace
        .people
        .iter()
        .filter(|row| row.person_id == person_id);
    let first = rows.next().ok_or(AdminError::NotFound)?;
    if first.company_id != workspace.company_id {
        return Err(AdminError::NotFound);
    }
    if !section.permitted(access) {
        return Err(AdminError::Forbidden);
    }
    if rows.next().is_some() {
        return Err(AdminError::Unavailable(
            "multiple engagements for person".into(),
        ));
    }
    Ok(PersonRecord {
        person: first.clone(),
        section,
    })
}

fn can_read_directory(iam_read: bool, scope_kind: &str) -> bool {
    iam_read && !matches!(scope_kind, "branch" | "department")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrganizationIndexRecord {
    pub company_id: String,
    pub actor_id: String,
    pub can_manage: bool,
    pub can_move_people: bool,
    pub can_read_directory: bool,
    pub engagement_ids: Vec<String>,
    pub position_ids: Vec<String>,
    pub node_ids: Vec<String>,
    pub level_ids: Vec<String>,
}

pub fn organization_index_record(
    workspace: &TechnologyOrganizationWorkspace,
    access: &Access,
    company_id: &str,
) -> Result<OrganizationIndexRecord, AdminError> {
    if company_id.is_empty() || company_id != workspace.company_id {
        return Err(AdminError::NotFound);
    }
    company_check(
        Some(company_id),
        workspace
            .people
            .iter()
            .map(|row| row.company_id.as_str())
            .chain(
                workspace
                    .positions
                    .iter()
                    .map(|row| row.company_id.as_str()),
            ),
        "company mismatch in technology organization",
    )?;
    Ok(OrganizationIndexRecord {
        company_id: workspace.company_id.clone(),
        actor_id: workspace.actor_id.clone(),
        can_manage: workspace.can_manage,
        can_move_people: workspace.can_move_people,
        can_read_directory: can_read_directory(
            access.iam_read,
            access.scope_kind.as_deref().unwrap_or("holding"),
        ),
        engagement_ids: workspace
            .people
            .iter()
            .map(|row| row.engagement_id.clone())
            .collect(),
        position_ids: workspace.positions.iter().map(|row| row.id.clone()).collect(),
        node_ids: workspace.nodes.iter().map(|row| row.id.clone()).collect(),
        level_ids: workspace.levels.iter().map(|row| row.id.clone()).collect(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectorySection {
    Connections,
    Mappings,
    Objects,
    Work,
}

impl DirectorySection {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "connections" => Some(Self::Connections),
            "mappings" => Some(Self::Mappings),
            "objects" => Some(Self::Objects),
            "work" => Some(Self::Work),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connections => "connections",
            Self::Mappings => "mappings",
            Self::Objects => "objects",
            Self::Work => "work",
        }
    }

    pub fn all() -> [Self; 4] {
        [Self::Connections, Self::Mappings, Self::Objects, Self::Work]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryIndexRecord {
    pub company_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub sections: Vec<DirectorySection>,
    pub assignment_ids: Vec<String>,
    pub role_ids: Vec<String>,
}

pub fn directory_index_record(
    workspace: &IamWorkspace,
    access: &Access,
) -> Result<DirectoryIndexRecord, AdminError> {
    company_check(
        None,
        workspace.assignments.iter().map(|row| row.company_id.as_str()),
        "company mismatch in iam assignment workspace",
    )?;
    if !can_read_directory(access.iam_read, &workspace.scope_kind) {
        return Err(AdminError::Forbidden);
    }
    let company_id = workspace
        .assignments
        .first()
        .map(|row| row.company_id.clone())
        .filter(|company_id| !company_id.is_empty())
        .ok_or_else(|| {
            AdminError::Unavailable("company mismatch in iam assignment workspace".into())
        })?;
    Ok(DirectoryIndexRecord {
        company_id,
        scope_kind: workspace.scope_kind.clone(),
        scope_node_id: workspace.scope_node_id.clone(),
        sections: DirectorySection::all().to_vec(),
        assignment_ids: workspace
            .assignments
            .iter()
            .map(|row| row.id.clone())
            .collect(),
        role_ids: workspace.roles.iter().map(|row| row.id.clone()).collect(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourcesSection {
    Accounts,
    Groups,
    Packages,
    Policies,
    Tasks,
}

impl ResourcesSection {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "accounts" => Some(Self::Accounts),
            "groups" => Some(Self::Groups),
            "packages" => Some(Self::Packages),
            "policies" => Some(Self::Policies),
            "tasks" => Some(Self::Tasks),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accounts => "accounts",
            Self::Groups => "groups",
            Self::Packages => "packages",
            Self::Policies => "policies",
            Self::Tasks => "tasks",
        }
    }

    pub fn all() -> [Self; 5] {
        [
            Self::Accounts,
            Self::Groups,
            Self::Packages,
            Self::Policies,
            Self::Tasks,
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourcesIndexRecord {
    pub company_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub sections: Vec<ResourcesSection>,
    pub assignment_ids: Vec<String>,
    pub role_ids: Vec<String>,
}

pub fn resources_index_record(
    workspace: &IamWorkspace,
    access: &Access,
) -> Result<ResourcesIndexRecord, AdminError> {
    company_check(
        None,
        workspace.assignments.iter().map(|row| row.company_id.as_str()),
        "company mismatch in iam assignment workspace",
    )?;
    if !access.iam_read {
        return Err(AdminError::Forbidden);
    }
    let company_id = workspace
        .assignments
        .first()
        .map(|row| row.company_id.clone())
        .filter(|company_id| !company_id.is_empty())
        .ok_or_else(|| {
            AdminError::Unavailable("company mismatch in iam assignment workspace".into())
        })?;
    Ok(ResourcesIndexRecord {
        company_id,
        scope_kind: workspace.scope_kind.clone(),
        scope_node_id: workspace.scope_node_id.clone(),
        sections: ResourcesSection::all().to_vec(),
        assignment_ids: workspace
            .assignments
            .iter()
            .map(|row| row.id.clone())
            .collect(),
        role_ids: workspace.roles.iter().map(|row| row.id.clone()).collect(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisioningDraft {
    pub engagement_ids: Vec<String>,
    pub source_kind: String,
    pub package_id: Option<String>,
    pub revision: Option<i64>,
    pub exclude: Vec<String>,
    pub valid_until: i64,
    pub restore_access: bool,
    pub revoke_only: bool,
    pub revoke_application_ids: Vec<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewEmployee {
    pub id: String,
    pub name: String,
    pub package_name: String,
    pub revision: i64,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub retained: Vec<String>,
    pub reviews: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisioningPreview {
    pub token: String,
    pub employees: Vec<PreviewEmployee>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisioningChange {
    pub id: String,
    pub status: String,
    pub reviews: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldSyncDirection {
    Read,
    Write,
}

impl FieldSyncDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSyncDraft {
    pub connection_id: String,
    pub person_id: String,
    pub direction: FieldSyncDirection,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSyncChange {
    pub label: String,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSyncPreview {
    pub token: String,
    pub person_name: String,
    pub changes: Vec<FieldSyncChange>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSyncImpact {
    pub members_added: Vec<String>,
    pub members_removed: Vec<String>,
    pub access_removed: Vec<String>,
    pub access_pending: Vec<String>,
    pub access_blocked: Vec<String>,
    pub matching_people: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldSyncReceipt {
    Read {
        id: String,
        token: String,
        impact: FieldSyncImpact,
    },
    Write {
        id: String,
        review_id: String,
        status: String,
    },
}

pub const BRAND_LIMIT: usize = 1000;
pub const BRAND_HISTORY_LIMIT: usize = 200;
pub const BRAND_REASON_LIMIT: usize = 4000;
pub const BRAND_VERSION_LIMIT: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandIdentity {
    pub short_name: String,
    pub tagline: String,
    pub accent_color: String,
    pub logo_publication_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrandCategory {
    Identity,
    Visual,
}

impl BrandCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Visual => "visual",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "identity" => Some(Self::Identity),
            "visual" => Some(Self::Visual),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandDraft {
    pub id: String,
    pub company_id: String,
    pub based_revision: i64,
    pub identity: BrandIdentity,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandVersion {
    pub id: String,
    pub company_id: String,
    pub revision: i64,
    pub identity: BrandIdentity,
    pub draft_id: String,
    pub draft_version: i64,
    pub created_by: String,
    pub published_by: String,
    pub published_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandActive {
    pub id: String,
    pub company_id: String,
    pub revision: i64,
    pub identity: BrandIdentity,
    pub draft_id: String,
    pub draft_version: i64,
    pub created_by: String,
    pub published_by: String,
    pub published_at: i64,
    pub active_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandLock {
    pub company_id: String,
    pub category: BrandCategory,
    pub locked: bool,
    pub version: i64,
    pub updated_by: String,
    pub reason: String,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandEvent {
    pub id: String,
    pub company_id: String,
    pub record_id: String,
    pub action: String,
    pub version: i64,
    pub actor_id: String,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandMedia {
    pub id: String,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandWorkspace {
    pub drafts: Vec<BrandDraft>,
    pub versions: Vec<BrandVersion>,
    pub locks: Vec<BrandLock>,
    pub history: Vec<BrandEvent>,
    pub active: Option<BrandActive>,
    pub initial: BrandIdentity,
    pub media: Vec<BrandMedia>,
    pub actor_id: String,
    pub can_manage: bool,
    pub can_lock: bool,
}

impl BrandWorkspace {
    pub fn published_version(&self) -> i64 {
        self.active.as_ref().map(|row| row.active_version).unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrandRoute {
    Identity,
    History,
    Media,
}

impl BrandRoute {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "identity" => Some(Self::Identity),
            "history" => Some(Self::History),
            "media" => Some(Self::Media),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::History => "history",
            Self::Media => "media",
        }
    }

    pub fn permitted(self, access: &Access, can_manage: bool) -> bool {
        if !(access.ai_read && access.modules.iter().any(|module| module == "brand")) {
            return false;
        }
        self != Self::Media || can_manage || access.is_holding_owner()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandRecord {
    pub section: BrandRoute,
    pub company_id: String,
    pub actor_id: String,
    pub can_manage: bool,
    pub can_lock: bool,
    pub draft_ids: Vec<String>,
    pub version_ids: Vec<String>,
    pub history_ids: Vec<String>,
    pub media_ids: Vec<String>,
    pub active_id: Option<String>,
}

pub fn brand_record(
    workspace: &BrandWorkspace,
    access: &Access,
    company_id: &str,
    section: &str,
) -> Result<BrandRecord, AdminError> {
    let section = BrandRoute::parse(section).ok_or(AdminError::NotFound)?;
    if !section.permitted(access, workspace.can_manage) {
        return Err(AdminError::Forbidden);
    }
    if company_id.is_empty() {
        return Err(AdminError::NotFound);
    }
    company_check(
        None,
        workspace
            .drafts
            .iter()
            .map(|row| row.company_id.as_str())
            .chain(
                workspace
                    .versions
                    .iter()
                    .map(|row| row.company_id.as_str()),
            )
            .chain(workspace.locks.iter().map(|row| row.company_id.as_str()))
            .chain(workspace.history.iter().map(|row| row.company_id.as_str()))
            .chain(workspace.active.iter().map(|row| row.company_id.as_str())),
        "company mismatch in brand identity workspace",
    )?;
    let tenant = workspace
        .active
        .as_ref()
        .map(|row| row.company_id.as_str())
        .or_else(|| {
            workspace
                .drafts
                .first()
                .map(|row| row.company_id.as_str())
        })
        .or_else(|| {
            workspace
                .versions
                .first()
                .map(|row| row.company_id.as_str())
        })
        .or_else(|| {
            workspace
                .locks
                .first()
                .map(|row| row.company_id.as_str())
        })
        .or_else(|| {
            workspace
                .history
                .first()
                .map(|row| row.company_id.as_str())
        })
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            AdminError::Unavailable("company mismatch in brand identity workspace".into())
        })?;
    if company_id != tenant {
        return Err(AdminError::NotFound);
    }
    Ok(BrandRecord {
        section,
        company_id: tenant.to_owned(),
        actor_id: workspace.actor_id.clone(),
        can_manage: workspace.can_manage,
        can_lock: workspace.can_lock,
        draft_ids: if section == BrandRoute::Identity {
            workspace.drafts.iter().map(|row| row.id.clone()).collect()
        } else {
            Vec::new()
        },
        version_ids: if section == BrandRoute::Identity {
            workspace.versions.iter().map(|row| row.id.clone()).collect()
        } else {
            Vec::new()
        },
        history_ids: if section == BrandRoute::History {
            workspace.history.iter().map(|row| row.id.clone()).collect()
        } else {
            Vec::new()
        },
        media_ids: if section == BrandRoute::Media {
            workspace.media.iter().map(|row| row.id.clone()).collect()
        } else {
            Vec::new()
        },
        active_id: if section == BrandRoute::Identity {
            workspace.active.as_ref().map(|row| row.id.clone())
        } else {
            None
        },
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandChange {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub published_id: Option<String>,
    pub revision: Option<i64>,
    pub published_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandRollbackChange {
    pub id: String,
    pub revision: i64,
    pub published_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrandLockChange {
    pub category: BrandCategory,
    pub locked: bool,
    pub version: i64,
}

pub const BILLING_LIMIT: usize = 500;
pub const BILLING_AUDIT_LIMIT: usize = 100;
pub const BILLING_REASON_LIMIT: usize = 1000;
pub const BILLING_VERSION_LIMIT: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingAccount {
    pub holding_id: String,
    pub version: i64,
    pub customer_id: Option<String>,
    pub payment_mode: String,
    pub consent_at: Option<i64>,
    pub setup_state: Option<String>,
    pub card_present: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingEnrollment {
    pub id: String,
    pub plan_id: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub pending_plan: Option<String>,
    pub pending_end: bool,
    pub effective_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingPlan {
    pub id: String,
    pub revision: i64,
    pub name: String,
    pub support_satang: i64,
    pub effective_month: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingPeriod {
    pub id: String,
    pub month: String,
    pub start_at: i64,
    pub end_at: i64,
    pub plan_id: String,
    pub plan_revision: i64,
    pub support_satang: i64,
    pub costs_complete: bool,
    pub closed_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingCost {
    pub id: String,
    pub period_id: String,
    pub category: String,
    pub amount_satang: i64,
    pub service_start: i64,
    pub service_end: i64,
    pub note: String,
    pub simulated: bool,
    pub evidence_id: Option<String>,
    pub invoice_id: Option<String>,
    pub original_invoice_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingInvoice {
    pub id: String,
    pub period_id: String,
    pub kind: String,
    pub status: String,
    pub total_satang: i64,
    pub line_count: i64,
    pub stripe_id: Option<String>,
    pub has_hosted_url: bool,
    pub has_pdf_url: bool,
    pub due_at: Option<i64>,
    pub payment_state: Option<String>,
    pub created_at: i64,
    pub original_invoice_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingLine {
    pub id: String,
    pub invoice_id: String,
    pub description: String,
    pub amount_satang: i64,
    pub service_start: i64,
    pub service_end: i64,
    pub cost_id: Option<String>,
    pub simulated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingSource {
    pub id: String,
    pub kind: Option<String>,
    pub description: Option<String>,
    pub provider: Option<String>,
    pub funding_source: Option<String>,
    pub request_status: Option<String>,
    pub gateway_status: Option<String>,
    pub measured_quantity: Option<String>,
    pub amount_satang: Option<i64>,
    pub verified_provider_cost_satang: Option<i64>,
    pub reconciliation_status: Option<String>,
    pub statement_id: Option<String>,
    pub evidence_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingAudit {
    pub id: String,
    pub actor: String,
    pub action: String,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingJob {
    pub id: String,
    pub state: String,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingLegacy {
    pub status: String,
    pub subscription_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingWorkspace {
    pub now: i64,
    pub account: Option<BillingAccount>,
    pub enrollment: Option<BillingEnrollment>,
    pub plans: Vec<BillingPlan>,
    pub periods: Vec<BillingPeriod>,
    pub costs: Vec<BillingCost>,
    pub invoices: Vec<BillingInvoice>,
    pub audit: Vec<BillingAudit>,
    pub jobs: Vec<BillingJob>,
    pub legacy: Option<BillingLegacy>,
    pub can_manage: bool,
}

impl BillingWorkspace {
    pub fn account_version(&self) -> Option<i64> {
        self.account.as_ref().map(|row| row.version)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingRecord {
    pub holding_id: String,
    pub can_manage: bool,
    pub account_version: Option<i64>,
    pub plan_ids: Vec<String>,
    pub period_ids: Vec<String>,
    pub cost_ids: Vec<String>,
    pub invoice_ids: Vec<String>,
}

pub fn billing_record(
    workspace: &BillingWorkspace,
    access: &Access,
    holding_id: &str,
) -> Result<BillingRecord, AdminError> {
    if !(access.manage_erpx_access && access.can_usage_read()) {
        return Err(AdminError::Forbidden);
    }
    if holding_id.is_empty() {
        return Err(AdminError::NotFound);
    }
    if workspace
        .account
        .as_ref()
        .is_some_and(|row| row.holding_id != holding_id)
    {
        return Err(AdminError::Unavailable(
            "billing workspace holding mismatch".into(),
        ));
    }
    Ok(BillingRecord {
        holding_id: holding_id.to_owned(),
        can_manage: workspace.can_manage,
        account_version: workspace.account_version(),
        plan_ids: workspace.plans.iter().map(|row| row.id.clone()).collect(),
        period_ids: workspace.periods.iter().map(|row| row.id.clone()).collect(),
        cost_ids: workspace.costs.iter().map(|row| row.id.clone()).collect(),
        invoice_ids: workspace.invoices.iter().map(|row| row.id.clone()).collect(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingStatementRecord {
    pub invoice: BillingInvoice,
    pub holding_id: String,
    pub can_manage: bool,
}

pub fn billing_statement_record(
    workspace: &BillingWorkspace,
    access: &Access,
    holding_id: &str,
    id: &str,
    section: &str,
) -> Result<BillingStatementRecord, AdminError> {
    if section != "overview" {
        return Err(AdminError::NotFound);
    }
    if !(access.manage_erpx_access && access.can_usage_read()) {
        return Err(AdminError::Forbidden);
    }
    if holding_id.is_empty() || id.is_empty() {
        return Err(AdminError::NotFound);
    }
    if workspace
        .account
        .as_ref()
        .is_some_and(|row| row.holding_id != holding_id)
    {
        return Err(AdminError::Unavailable(
            "billing workspace holding mismatch".into(),
        ));
    }
    let invoice = workspace
        .invoices
        .iter()
        .find(|row| row.id == id)
        .ok_or(AdminError::NotFound)?;
    if !workspace
        .periods
        .iter()
        .any(|row| row.id == invoice.period_id)
    {
        return Err(AdminError::Unavailable(
            "malformed billing invoice row".into(),
        ));
    }
    Ok(BillingStatementRecord {
        invoice: invoice.clone(),
        holding_id: holding_id.to_owned(),
        can_manage: workspace.can_manage,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingCostRecord {
    pub cost: BillingCost,
    pub holding_id: String,
    pub can_manage: bool,
}

pub fn billing_cost_record(
    workspace: &BillingWorkspace,
    access: &Access,
    holding_id: &str,
    id: &str,
    section: &str,
) -> Result<BillingCostRecord, AdminError> {
    if section != "overview" {
        return Err(AdminError::NotFound);
    }
    if !(access.manage_erpx_access && access.can_usage_read()) {
        return Err(AdminError::Forbidden);
    }
    if holding_id.is_empty() || id.is_empty() {
        return Err(AdminError::NotFound);
    }
    if workspace
        .account
        .as_ref()
        .is_some_and(|row| row.holding_id != holding_id)
    {
        return Err(AdminError::Unavailable(
            "billing workspace holding mismatch".into(),
        ));
    }
    let cost = workspace
        .costs
        .iter()
        .find(|row| row.id == id)
        .ok_or(AdminError::NotFound)?;
    if !workspace
        .periods
        .iter()
        .any(|row| row.id == cost.period_id)
    {
        return Err(AdminError::Unavailable(
            "malformed billing cost row".into(),
        ));
    }
    Ok(BillingCostRecord {
        cost: cost.clone(),
        holding_id: holding_id.to_owned(),
        can_manage: workspace.can_manage,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingLineRecord {
    pub line: BillingLine,
    pub holding_id: String,
    pub can_manage: bool,
}

pub fn billing_line_record(
    workspace: &BillingWorkspace,
    access: &Access,
    holding_id: &str,
    line: &BillingLine,
    section: &str,
) -> Result<BillingLineRecord, AdminError> {
    if section != "overview" {
        return Err(AdminError::NotFound);
    }
    if !(access.manage_erpx_access && access.can_usage_read()) {
        return Err(AdminError::Forbidden);
    }
    if holding_id.is_empty() || line.id.is_empty() || line.invoice_id.is_empty() {
        return Err(AdminError::NotFound);
    }
    if workspace
        .account
        .as_ref()
        .is_some_and(|row| row.holding_id != holding_id)
    {
        return Err(AdminError::Unavailable(
            "billing workspace holding mismatch".into(),
        ));
    }
    if !line.id.starts_with(&format!("{}:", line.invoice_id)) {
        return Err(AdminError::Unavailable(
            "malformed billing line row".into(),
        ));
    }
    if !workspace
        .invoices
        .iter()
        .any(|row| row.id == line.invoice_id)
    {
        return Err(AdminError::NotFound);
    }
    Ok(BillingLineRecord {
        line: line.clone(),
        holding_id: holding_id.to_owned(),
        can_manage: workspace.can_manage,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingCostDraft {
    pub period_id: String,
    pub cost_id: Option<String>,
    pub category: String,
    pub amount_satang: i64,
    pub service_start: i64,
    pub service_end: i64,
    pub note: String,
    pub simulated: bool,
    pub evidence_id: Option<String>,
    pub original_invoice_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingChange {
    pub ok: bool,
}

pub const USAGE_COMPANY_LIMIT: usize = 200;
pub const USAGE_GENERATION_LIMIT: i64 = 1_000_000_000;
pub const USAGE_ITEM_LIMIT: usize = 10_000;
pub const USAGE_HOLDING_LIMIT: usize = 1_000;
pub const USAGE_ID_LIMIT: usize = 500;
pub const USAGE_NAME_LIMIT: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveUsage {
    pub company_id: String,
    pub month: String,
    pub generation_jobs: i64,
}

pub const FEEDBACK_BODY_LIMIT: usize = 3000;
pub const FEEDBACK_ROWS_LIMIT: usize = 100;
pub const FEEDBACK_REPORTS_LIMIT: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BetaFeedbackRow {
    pub id: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BetaReportRow {
    pub id: String,
    pub post_id: String,
    pub reason: String,
    pub state: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedbackWorkspace {
    pub feedback: Vec<BetaFeedbackRow>,
    pub reports: Vec<BetaReportRow>,
}

pub fn feedback_body_of(body: &str) -> Result<String, AdminError> {
    let trimmed = body.trim();
    if trimmed.is_empty() || trimmed.chars().count() > FEEDBACK_BODY_LIMIT {
        return Err(AdminError::Invalid(
            "Write feedback of at most 3,000 characters.".into(),
        ));
    }
    if trimmed.chars().any(|c| {
        matches!(
            c,
            '\u{0000}'..='\u{0008}' | '\u{000b}' | '\u{000c}' | '\u{000e}'..='\u{001f}' | '\u{007f}'
        )
    }) {
        return Err(AdminError::Invalid(
            "Feedback contains unsupported characters.".into(),
        ));
    }
    Ok(trimmed.to_owned())
}

pub fn can_read_feedback_reports(access: &Access) -> bool {
    access.is_holding_owner()
}

fn feedback_text_of(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= FEEDBACK_BODY_LIMIT
        && !value.chars().any(|c| {
            matches!(
                c,
                '\u{0000}'..='\u{0008}'
                    | '\u{000b}'
                    | '\u{000c}'
                    | '\u{000e}'..='\u{001f}'
                    | '\u{007f}'
            )
        })
}

fn feedback_workspace_of(data: &Value) -> Result<FeedbackWorkspace, AdminError> {
    let malformed = || AdminError::Unavailable("malformed beta feedback settings response".into());
    let feedback_rows = data
        .get("feedback")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if feedback_rows.len() > FEEDBACK_ROWS_LIMIT {
        return Err(malformed());
    }
    let mut feedback = Vec::with_capacity(feedback_rows.len());
    let mut seen_feedback = std::collections::HashSet::new();
    for row in feedback_rows {
        let id = req_text(row, "id", 200).ok_or_else(malformed)?;
        if !seen_feedback.insert(id.clone()) {
            return Err(malformed());
        }
        let body = row
            .get("body")
            .and_then(Value::as_str)
            .filter(|value| feedback_text_of(value))
            .ok_or_else(malformed)?
            .to_owned();
        feedback.push(BetaFeedbackRow { id, body });
    }
    let report_rows = data
        .get("reports")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if report_rows.len() > FEEDBACK_REPORTS_LIMIT {
        return Err(malformed());
    }
    let mut reports = Vec::with_capacity(report_rows.len());
    let mut seen_reports = std::collections::HashSet::new();
    for row in report_rows {
        let id = req_text(row, "id", 200).ok_or_else(malformed)?;
        if !seen_reports.insert(id.clone()) {
            return Err(malformed());
        }
        reports.push(BetaReportRow {
            id,
            post_id: req_text(row, "post_id", 200).ok_or_else(malformed)?,
            reason: req_text(row, "reason", 500).ok_or_else(malformed)?,
            state: req_text(row, "state", 100).ok_or_else(malformed)?,
        });
    }
    Ok(FeedbackWorkspace { feedback, reports })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageItem {
    pub id: String,
    pub holding_id: String,
    pub company_id: String,
    pub company_name: String,
    pub branch_id: Option<String>,
    pub branch_name: Option<String>,
    pub kind: String,
    pub quantity: i64,
    pub unit: String,
    pub period: String,
    pub source: String,
    pub pricing_status: String,
    pub funding_source: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub average_daily_bytes: i64,
    pub request_status: Option<String>,
    pub gateway_status: Option<String>,
    pub provider: Option<String>,
    pub cost_status: String,
    pub verified_cost_satang: Option<i64>,
    pub cost_evidence_key: Option<String>,
    pub cost_reconciled_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageGroup {
    pub id: String,
    pub name: String,
    pub period: String,
    pub holding_id: String,
    pub company_id: Option<String>,
    pub branch_id: Option<String>,
    pub unassigned: bool,
}

struct UsageReport {
    items: Vec<UsageItem>,
    groups: Vec<UsageGroup>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageRecord {
    pub month: String,
    pub holding_id: Option<String>,
    pub item_ids: Vec<String>,
    pub group_ids: Vec<String>,
}

pub fn usage_record(
    report: &UsageReport,
    access: &Access,
    month: &str,
    holding_id: Option<&str>,
) -> Result<UsageRecord, AdminError> {
    if !(access.manage_erpx_access && access.can_usage_read()) {
        return Err(AdminError::Forbidden);
    }
    if !usage_month_ok(month) {
        return Err(AdminError::Invalid(
            "Use a UTC month as YYYY-MM.".into(),
        ));
    }
    if report
        .items
        .iter()
        .any(|row| row.period != month)
        || report.groups.iter().any(|row| row.period != month)
    {
        return Err(AdminError::Unavailable(
            "usage report month mismatch".into(),
        ));
    }
    let holding_id = holding_id.filter(|value| !value.is_empty());
    Ok(UsageRecord {
        month: month.to_owned(),
        holding_id: holding_id.map(str::to_owned),
        item_ids: report
            .items
            .iter()
            .filter(|row| holding_id.map_or(true, |want| row.holding_id == want))
            .map(|row| row.id.clone())
            .collect(),
        group_ids: report
            .groups
            .iter()
            .filter(|row| holding_id.map_or(true, |want| row.holding_id == want))
            .map(|row| row.id.clone())
            .collect(),
    })
}

pub const READINESS_REASON_LIMIT: usize = 2_000;
pub const READINESS_FILES_LIMIT: usize = 30;
pub const READINESS_VERSION_LIMIT: i64 = 1_000_000_000;
pub const READINESS_BLOCKER_LIMIT: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadinessScope {
    Production,
    Legal,
}

impl ReadinessScope {
    pub fn version(self) -> &'static str {
        match self {
            Self::Production => "thai-hotel-v1-crm-analytics",
            Self::Legal => "legal-th-operations-v1",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "thai-hotel-v1-crm-analytics" => Some(Self::Production),
            "legal-th-operations-v1" => Some(Self::Legal),
            _ => None,
        }
    }

    pub fn criteria(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Production => READINESS_PRODUCTION_CRITERIA,
            Self::Legal => READINESS_LEGAL_CRITERIA,
        }
    }
}

const READINESS_PRODUCTION_CRITERIA: &[(&str, &str)] = &[
    ("documentation", "organization.manage"),
    ("hotel", "pms.approve"),
    ("crm_analytics", "commerce.approve"),
    ("marketing_analytics", "records.write"),
    ("restaurant", "pos.approve"),
    ("procurement", "organization.manage"),
    ("hr", "people.manage"),
    ("thai_payroll", "payroll.approve"),
    ("ai", "organization.manage"),
    ("money_access", "finance.approve"),
    ("release", "organization.manage"),
    ("operations", "organization.manage"),
    ("hotel_signoff", "pms.approve"),
    ("payroll_signoff", "payroll.approve"),
    ("finance_signoff", "finance.approve"),
];

const READINESS_LEGAL_CRITERIA: &[(&str, &str)] = &[
    ("legal_workflows", "legal.manage"),
    ("legal_content", "legal.manage"),
    ("legal_access", "organization.manage"),
    ("legal_documents", "legal.manage"),
    ("legal_ai", "legal.manage"),
    ("legal_release", "organization.manage"),
    ("legal_operations", "organization.manage"),
];

pub fn readiness_criterion_permission(id: &str) -> Option<&'static str> {
    READINESS_PRODUCTION_CRITERIA
        .iter()
        .chain(READINESS_LEGAL_CRITERIA.iter())
        .find(|(candidate, _)| *candidate == id)
        .map(|(_, permission)| *permission)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessInputs {
    pub scope_version: String,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub setup_accepted: bool,
    pub establishment_count: i64,
    pub currency_compatible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessGate {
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
pub struct ReadinessEvidenceFile {
    pub reference: String,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessEvidenceEntry {
    pub criterion_id: String,
    pub summary: String,
    pub files: Vec<ReadinessEvidenceFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessRelease {
    pub id: String,
    pub version: i64,
    pub requested_by: String,
    pub reason: String,
    pub scope_version: String,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub evidence_sha256: String,
    pub evidence: Vec<ReadinessEvidenceEntry>,
    pub revoked_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessWorkspace {
    pub state: String,
    pub inputs: ReadinessInputs,
    pub release: Option<ReadinessRelease>,
    pub gates: Vec<ReadinessGate>,
    pub blockers: Vec<String>,
    pub can_submit: bool,
    pub permissions: Vec<String>,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessSubmitDraft {
    pub scope: ReadinessScope,
    pub software_version: String,
    pub expected_configuration_revision: i64,
    pub expected_setup_version: i64,
    pub reason: String,
    pub evidence: Vec<ReadinessEvidenceEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadinessReviewState {
    Pending,
    Passed,
}

impl ReadinessReviewState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Passed => "passed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "passed" => Some(Self::Passed),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessReviewDraft {
    pub expected_version: i64,
    pub criterion_id: String,
    pub state: ReadinessReviewState,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessRevokeDraft {
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessSubmitReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessReviewReceipt {
    pub id: String,
    pub version: i64,
    pub criterion_id: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessRevokeReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

pub const OPS_ROW_LIMIT: usize = 500;
pub const OPS_SLOT_LIMIT: usize = 200;
pub const OPS_HOLDING_LIMIT: usize = 500;
pub const OPS_DEAD_LIMIT: usize = 20;
pub const OPS_PENDING_LIMIT: usize = 500;
pub const OPS_REASON_LIMIT: usize = 1000;
pub const OPS_HOLDING_ID_LIMIT: usize = 24;
pub const OPS_SLUG_LIMIT: usize = 40;
pub const OPS_DISPLAY_LIMIT: usize = 120;
pub const OPS_EVENT_LIMIT: usize = 181;
pub const OPS_ERROR_LIMIT: usize = 64;
pub const OPS_HEALTH_LIMIT: usize = 100;
pub const MIGRATION_TRACK: &str = "holding-write";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformSlot {
    pub id: String,
    pub write_binding: String,
    pub read_binding: String,
    pub files_binding: String,
    pub beta: bool,
    pub internal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformProvisionRow {
    pub id: String,
    pub holding_id: String,
    pub slug: String,
    pub display_name: String,
    pub status: String,
    pub version: i64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformDeadLetterRow {
    pub id: String,
    pub event_type: String,
    pub aggregate_id: String,
    pub aggregate_version: i64,
    pub attempts: i64,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlHealthRow {
    pub service: String,
    pub heartbeat_at: i64,
    pub details: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformHoldingOp {
    pub id: String,
    pub slug: String,
    pub display_name: String,
    pub status: String,
    pub pending_events: i64,
    pub dead_letter_events: i64,
    pub claimed_events: i64,
    pub oldest_pending_at: Option<i64>,
    pub job_heartbeat_at: Option<i64>,
    pub error: Option<String>,
    pub dead_letters: Vec<PlatformDeadLetterRow>,
    pub migration_track: String,
    pub migration_applied: i64,
    pub migration_pending: Vec<String>,
    pub migration_latest: Option<String>,
    pub migration_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationsWorkspace {
    pub actor_role: String,
    pub generated_at: i64,
    pub control_health: Vec<ControlHealthRow>,
    pub provision_rows: Vec<PlatformProvisionRow>,
    pub slots: Vec<PlatformSlot>,
    pub holdings: Vec<PlatformHoldingOp>,
    pub total_holdings: i64,
    pub total_pending: i64,
    pub total_dead: i64,
    pub total_claimed: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisionHoldingDraft {
    pub holding_id: String,
    pub slug: String,
    pub display_name: String,
    pub write_binding: String,
    pub read_binding: String,
    pub files_binding: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisionHoldingResult {
    pub id: String,
    pub holding_id: String,
    pub slug: String,
    pub display_name: String,
    pub status: String,
    pub version: i64,
    pub activated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoverDeadLetterDraft {
    pub holding_id: String,
    pub event_id: String,
    pub expected_attempts: i64,
    pub expected_last_error: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoverDeadLetterResult {
    pub event_id: String,
    pub holding_id: String,
    pub status: String,
    pub previous_attempts: i64,
    pub previous_error: Option<String>,
    pub recovered_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunMigrationDraft {
    pub holding_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunMigrationResult {
    pub run_id: String,
    pub holding_id: String,
    pub track: String,
    pub status: String,
    pub applied_before: i64,
    pub applied_after: i64,
    pub pending: Vec<String>,
    pub finished_at: i64,
}

pub const COMMERCIAL_ID_LIMIT: usize = 100;
pub const COMMERCIAL_GRANT_LIMIT: usize = 500;
pub const COMMERCIAL_PACKAGE_LIMIT: usize = 500;
pub const COMMERCIAL_CHANGE_LIMIT: usize = 100;
pub const COMMERCIAL_CAPABILITY_LIMIT: usize = 256;
pub const COMMERCIAL_TEXT_LIMIT: usize = 1000;
pub const COMMERCIAL_COMPANY_LIMIT: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommercialPackageDefinition {
    pub id: String,
    pub version: i64,
    pub product_id: String,
    pub kind: String,
    pub visible_capabilities: Vec<String>,
    pub included_capabilities: Vec<String>,
    pub dependencies: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommercialPackageGrant {
    pub company_id: String,
    pub package_id: String,
    pub package_version: i64,
    pub state: String,
    pub starts_at: i64,
    pub ends_at: Option<i64>,
    pub version: i64,
    pub reason: String,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommercialPackageHistoryRight {
    pub company_id: String,
    pub package_id: String,
    pub package_version: i64,
    pub source_grant_version: i64,
    pub source_event_id: String,
    pub retained_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommercialPackagesOverview {
    pub company_id: String,
    pub revision: String,
    pub grants: Vec<CommercialPackageGrant>,
    pub history: Vec<CommercialPackageHistoryRight>,
    pub packages: Vec<CommercialPackageDefinition>,
    pub billing_mode: String,
    pub observed_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommercialCompany {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub holding_id: String,
    pub holding: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommercialCompanies {
    pub companies: Vec<CommercialCompany>,
    pub can_apply: bool,
}

pub fn selected_commercial_company<'a>(
    list: &'a CommercialCompanies,
    holding_id: Option<&str>,
    company_id: Option<&str>,
) -> Option<&'a CommercialCompany> {
    list.companies
        .iter()
        .find(|company| {
            company_id.is_none_or(|value| company.id == value)
                && holding_id.is_none_or(|value| company.holding_id == value)
        })
        .or_else(|| list.companies.first())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommercialPackageChange {
    pub expected_version: i64,
    pub grant: CommercialPackageGrant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommercialPackageBatchDraft {
    pub company_id: String,
    pub expected_revision: String,
    pub changes: Vec<CommercialPackageChange>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommercialPackagesPreview {
    pub company_id: String,
    pub expected_revision: String,
    pub before: Vec<CommercialPackageGrant>,
    pub after: Vec<CommercialPackageGrant>,
    pub review_token: String,
    pub review_expires_at: i64,
}

pub fn usage_company_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= USAGE_COMPANY_LIMIT
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn usage_month_ok(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() != 7
        || chars[4] != '-'
        || !chars
            .iter()
            .enumerate()
            .all(|(index, character)| index == 4 || character.is_ascii_digit())
    {
        return false;
    }
    let month = (chars[5] as u32 - '0' as u32) * 10 + (chars[6] as u32 - '0' as u32);
    chars[0] != '0' && (1..=12).contains(&month)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoolAction {
    ReplaceMembers,
    Retire,
}

impl PoolAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReplaceMembers => "replace-members",
            Self::Retire => "retire",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "replace-members" => Some(Self::ReplaceMembers),
            "retire" => Some(Self::Retire),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolChange {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentChange {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionAction {
    Approve,
    Reject,
    Retire,
}

impl VersionAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Reject => "reject",
            Self::Retire => "retire",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "approve" => Some(Self::Approve),
            "reject" => Some(Self::Reject),
            "retire" => Some(Self::Retire),
            _ => None,
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            Self::Approve => "approved",
            Self::Reject => "rejected",
            Self::Retire => "retired",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionChange {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentAction {
    Approve,
    Reject,
    Retire,
}

impl AgentAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Reject => "reject",
            Self::Retire => "retire",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "approve" => Some(Self::Approve),
            "reject" => Some(Self::Reject),
            "retire" => Some(Self::Retire),
            _ => None,
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            Self::Approve => "approved",
            Self::Reject => "rejected",
            Self::Retire => "retired",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentChange {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub const GOVERNANCE_LIMIT: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceWorkspace {
    pub now: i64,
    pub invocations: Vec<Invocation>,
    pub sessions: Vec<Session>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    AgentPool,
    AgentAssignment,
    AgentVersion,
    AgentInvocation,
    AgentSession,
    BrandDraft,
    BrandVersion,
    IamGroup,
    IamAssignment,
    BillingStatement,
    BillingCost,
    BillingLine,
    BillingSource,
    PlatformProvision,
    UsageGroup,
    UsageItem,
    Company,
    Branch,
    Department,
    Level,
    Person,
    Position,
    Team,
    Unassigned,
}

impl RecordKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AgentPool => "agent_pool",
            Self::AgentAssignment => "agent_assignment",
            Self::AgentVersion => "agent_version",
            Self::AgentInvocation => "agent_invocation",
            Self::AgentSession => "agent_session",
            Self::BrandDraft => "brand_draft",
            Self::BrandVersion => "brand_version",
            Self::IamGroup => "iam_group",
            Self::IamAssignment => "iam_assignment",
            Self::BillingStatement => "billing_statement",
            Self::BillingCost => "billing_cost",
            Self::BillingLine => "billing_line",
            Self::BillingSource => "billing_source",
            Self::PlatformProvision => "platform_provision",
            Self::UsageGroup => "usage_group",
            Self::UsageItem => "usage_item",
            Self::Company => "company",
            Self::Branch => "branch",
            Self::Department => "department",
            Self::Level => "level",
            Self::Person => "person",
            Self::Position => "position",
            Self::Team => "team",
            Self::Unassigned => "unassigned",
        }
    }

    pub fn evidence_kind(self) -> Option<&'static str> {
        match self {
            Self::AgentInvocation => Some("invocation"),
            Self::AgentSession => Some("session"),
            _ => None,
        }
    }

    pub fn governance_kind(self) -> bool {
        matches!(
            self,
            Self::AgentPool | Self::AgentAssignment | Self::AgentVersion
        )
    }

    pub fn brand_kind(self) -> bool {
        matches!(self, Self::BrandDraft | Self::BrandVersion)
    }

    pub fn billing_kind(self) -> bool {
        matches!(
            self,
            Self::BillingCost
                | Self::BillingStatement
                | Self::BillingLine
                | Self::BillingSource
        )
    }

    pub fn usage_kind(self) -> bool {
        matches!(self, Self::UsageGroup | Self::UsageItem)
    }

    pub fn parse(value: &str) -> Option<Self> {
        KINDS.iter().copied().find(|kind| kind.as_str() == value)
    }
}

pub const KINDS: [RecordKind; 24] = [
    RecordKind::AgentPool,
    RecordKind::AgentAssignment,
    RecordKind::AgentVersion,
    RecordKind::AgentInvocation,
    RecordKind::AgentSession,
    RecordKind::BrandDraft,
    RecordKind::BrandVersion,
    RecordKind::IamGroup,
    RecordKind::IamAssignment,
    RecordKind::BillingStatement,
    RecordKind::BillingCost,
    RecordKind::BillingLine,
    RecordKind::BillingSource,
    RecordKind::PlatformProvision,
    RecordKind::UsageGroup,
    RecordKind::UsageItem,
    RecordKind::Company,
    RecordKind::Branch,
    RecordKind::Department,
    RecordKind::Level,
    RecordKind::Person,
    RecordKind::Position,
    RecordKind::Team,
    RecordKind::Unassigned,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordDetail {
    Invocation(Invocation),
    Session(Session),
    Pool(Pool),
    Assignment(Assignment),
    Version(AgentVersion),
    IamAssignment(IamAssignment),
    IamGroup(IamGroup),
    BrandDraft(BrandDraft),
    BrandVersion(BrandVersion),
    BillingCost(BillingCost),
    BillingStatement(BillingInvoice),
    BillingLine(BillingLine),
    BillingSource(BillingSource),
    UsageItem(UsageItem),
    UsageGroup(UsageGroup),
    Person(TechnologyOrganizationPerson),
    PlatformProvision(PlatformProvisionRow),
}

impl RecordDetail {
    pub fn id(&self) -> &str {
        match self {
            Self::Invocation(row) => &row.id,
            Self::Session(row) => &row.id,
            Self::Pool(row) => &row.id,
            Self::Assignment(row) => &row.id,
            Self::Version(row) => &row.id,
            Self::IamAssignment(row) => &row.id,
            Self::IamGroup(row) => &row.id,
            Self::BrandDraft(row) => &row.id,
            Self::BrandVersion(row) => &row.id,
            Self::BillingCost(row) => &row.id,
            Self::BillingStatement(row) => &row.id,
            Self::BillingLine(row) => &row.id,
            Self::BillingSource(row) => &row.id,
            Self::UsageItem(row) => &row.id,
            Self::UsageGroup(row) => &row.id,
            Self::Person(row) => &row.person_id,
            Self::PlatformProvision(row) => &row.id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdminError {
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict(String),
    Invalid(String),
    Unavailable(String),
}

impl fmt::Display for AdminError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthorized => write!(f, "unauthorized"),
            Self::Forbidden => write!(f, "forbidden"),
            Self::NotFound => write!(f, "not found"),
            Self::Conflict(message) => write!(f, "conflict: {message}"),
            Self::Invalid(message) => write!(f, "invalid: {message}"),
            Self::Unavailable(message) => write!(f, "unavailable: {message}"),
        }
    }
}

impl std::error::Error for AdminError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, AdminError>> + Send + 'a>>;

pub trait AdminPort: Send + Sync {
    fn get_record<'a>(&'a self, kind: RecordKind, id: &'a str) -> Fut<'a, Option<RecordDetail>>;

    fn get_invocation<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invocation>> {
        Box::pin(async move {
            match self.get_record(RecordKind::AgentInvocation, id).await? {
                None => Ok(None),
                Some(RecordDetail::Invocation(row)) => {
                    if row.id != id {
                        return Err(AdminError::Unavailable("invocation id mismatch".into()));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Agent evidence response".into(),
                )),
            }
        })
    }

    fn get_session<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Session>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AdminError::Invalid("record id is required".into()));
            }
            match self.get_record(RecordKind::AgentSession, id).await? {
                None => Ok(None),
                Some(RecordDetail::Session(row)) => {
                    if row.id != id {
                        return Err(AdminError::Unavailable("session id mismatch".into()));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Agent evidence response".into(),
                )),
            }
        })
    }

    fn get_pool<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Pool>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AdminError::Invalid("record id is required".into()));
            }
            match self.get_record(RecordKind::AgentPool, id).await? {
                None => Ok(None),
                Some(RecordDetail::Pool(row)) => {
                    if row.id != id {
                        return Err(AdminError::Unavailable("pool id mismatch".into()));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Agent governance response".into(),
                )),
            }
        })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async move {
            match self.get_record(RecordKind::AgentAssignment, id).await? {
                None => Ok(None),
                Some(RecordDetail::Assignment(row)) => Ok(Some(row)),
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Agent governance response".into(),
                )),
            }
        })
    }

    fn get_version<'a>(&'a self, id: &'a str) -> Fut<'a, Option<AgentVersion>> {
        Box::pin(async move {
            match self.get_record(RecordKind::AgentVersion, id).await? {
                None => Ok(None),
                Some(RecordDetail::Version(row)) => Ok(Some(row)),
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Agent governance response".into(),
                )),
            }
        })
    }

    fn get_governance_workspace<'a>(&'a self) -> Fut<'a, GovernanceWorkspace> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "agent governance workspace read is not available in this workspace.".into(),
            ))
        })
    }

    fn get_evidence_workspace<'a>(&'a self) -> Fut<'a, EvidenceWorkspace> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "agent evidence workspace read is not available in this workspace.".into(),
            ))
        })
    }

    fn access<'a>(&'a self) -> Fut<'a, Access> {
        Box::pin(async move { Ok(Access::none()) })
    }

    fn change_session<'a>(
        &'a self,
        _id: &'a str,
        _action: SessionAction,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, SessionChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "session change is not available in this workspace.".into(),
            ))
        })
    }

    fn change_pool<'a>(
        &'a self,
        _id: &'a str,
        _action: PoolAction,
        _expected_version: i64,
        _user_ids: &'a [String],
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PoolChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "pool change is not available in this workspace.".into(),
            ))
        })
    }

    fn create_pool<'a>(
        &'a self,
        _name: &'a str,
        _user_ids: &'a [String],
        _key: &'a str,
    ) -> Fut<'a, PoolChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "pool create is not available in this workspace.".into(),
            ))
        })
    }

    fn change_assignment<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, AssignmentChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "assignment change is not available in this workspace.".into(),
            ))
        })
    }

    fn change_version<'a>(
        &'a self,
        _id: &'a str,
        _action: VersionAction,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, VersionChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "version change is not available in this workspace.".into(),
            ))
        })
    }

    fn get_agent<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Agent>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AdminError::Invalid("record id is required".into()));
            }
            let workspace = self.get_governance_workspace().await?;
            Ok(workspace.agents.into_iter().find(|row| row.id == id))
        })
    }

    fn create_agent<'a>(
        &'a self,
        _name: &'a str,
        _purpose: &'a str,
        _key: &'a str,
    ) -> Fut<'a, AgentChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "agent create is not available in this workspace.".into(),
            ))
        })
    }

    fn change_agent<'a>(
        &'a self,
        _id: &'a str,
        _action: AgentAction,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, AgentChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "agent change is not available in this workspace.".into(),
            ))
        })
    }

    fn get_iam_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IamAssignment>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AdminError::Invalid("record id is required".into()));
            }
            match self.get_record(RecordKind::IamAssignment, id).await? {
                None => Ok(None),
                Some(RecordDetail::IamAssignment(row)) => {
                    if row.id != id {
                        return Err(AdminError::Unavailable(
                            "iam assignment id mismatch".into(),
                        ));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in IAM assignment response".into(),
                )),
            }
        })
    }

    fn get_iam_group<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IamGroup>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AdminError::Invalid("record id is required".into()));
            }
            match self.get_record(RecordKind::IamGroup, id).await? {
                None => Ok(None),
                Some(RecordDetail::IamGroup(row)) => {
                    if row.id != id {
                        return Err(AdminError::Unavailable("iam group id mismatch".into()));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in IAM group response".into(),
                )),
            }
        })
    }

    fn get_iam_workspace<'a>(&'a self) -> Fut<'a, IamWorkspace> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "iam assignment workspace read is not available in this workspace.".into(),
            ))
        })
    }

    fn revoke_iam_assignment<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, IamChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "iam assignment revoke is not available in this workspace.".into(),
            ))
        })
    }

    fn suspend_iam_user<'a>(
        &'a self,
        _user_id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, IamUserChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "iam user suspend is not available in this workspace.".into(),
            ))
        })
    }

    fn restore_iam_user<'a>(
        &'a self,
        _user_id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, IamUserChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "iam user restore is not available in this workspace.".into(),
            ))
        })
    }

    fn revoke_iam_user_sessions<'a>(
        &'a self,
        _user_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, IamUserChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "iam user sessions revoke is not available in this workspace.".into(),
            ))
        })
    }

    fn save_iam_role<'a>(
        &'a self,
        _draft: &'a IamRoleDraft,
        _key: &'a str,
    ) -> Fut<'a, IamRoleSaveReceipt> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "iam role save is not available in this workspace.".into(),
            ))
        })
    }

    fn decide_iam_review<'a>(
        &'a self,
        _review_id: &'a str,
        _draft: &'a IamReviewDraft,
        _key: &'a str,
    ) -> Fut<'a, IamReviewReceipt> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "iam review decision is not available in this workspace.".into(),
            ))
        })
    }

    fn get_account_invitations<'a>(&'a self) -> Fut<'a, Vec<AccountInvitation>> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "account invitation list read is not available in this workspace.".into(),
            ))
        })
    }

    fn invite_person<'a>(
        &'a self,
        _person_id: &'a str,
        _draft: &'a InviteDraft,
        _key: &'a str,
    ) -> Fut<'a, InviteReceipt> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "account invitation send is not available in this workspace.".into(),
            ))
        })
    }

    fn retry_invitation<'a>(
        &'a self,
        _person_id: &'a str,
        _invitation_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, InvitationReceipt> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "invitation delivery retry is not available in this workspace.".into(),
            ))
        })
    }

    fn revoke_invitation<'a>(
        &'a self,
        _person_id: &'a str,
        _invitation_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, InvitationReceipt> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "invitation revoke is not available in this workspace.".into(),
            ))
        })
    }

    fn get_brand_workspace<'a>(&'a self) -> Fut<'a, BrandWorkspace> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "brand identity workspace read is not available in this workspace.".into(),
            ))
        })
    }

    fn get_brand_draft<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BrandDraft>> {
        Box::pin(async move {
            match self.get_record(RecordKind::BrandDraft, id).await? {
                None => Ok(None),
                Some(RecordDetail::BrandDraft(row)) => Ok(Some(row)),
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Brand identity response".into(),
                )),
            }
        })
    }

    fn get_brand_version<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BrandVersion>> {
        Box::pin(async move {
            match self.get_record(RecordKind::BrandVersion, id).await? {
                None => Ok(None),
                Some(RecordDetail::BrandVersion(row)) => Ok(Some(row)),
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Brand identity response".into(),
                )),
            }
        })
    }

    fn save_brand_draft<'a>(
        &'a self,
        _id: Option<&'a str>,
        _expected_version: Option<i64>,
        _expected_published_version: i64,
        _identity: &'a BrandIdentity,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, BrandChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "brand draft save is not available in this workspace.".into(),
            ))
        })
    }

    fn publish_brand_draft<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _expected_published_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, BrandChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "brand draft publish is not available in this workspace.".into(),
            ))
        })
    }

    fn cancel_brand_draft<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, BrandChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "brand draft cancel is not available in this workspace.".into(),
            ))
        })
    }

    fn rollback_brand_version<'a>(
        &'a self,
        _published_id: &'a str,
        _expected_published_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, BrandRollbackChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "brand version rollback is not available in this workspace.".into(),
            ))
        })
    }

    fn change_brand_category_lock<'a>(
        &'a self,
        _category: BrandCategory,
        _locked: bool,
        _expected_version: i64,
        _expected_published_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, BrandLockChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "brand category lock change is not available in this workspace.".into(),
            ))
        })
    }

    fn get_billing_workspace<'a>(&'a self) -> Fut<'a, BillingWorkspace> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "billing workspace read is not available in this workspace.".into(),
            ))
        })
    }

    fn get_billing_cost<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BillingCost>> {
        Box::pin(async move {
            match self.get_record(RecordKind::BillingCost, id).await? {
                None => Ok(None),
                Some(RecordDetail::BillingCost(row)) => {
                    if row.id != id {
                        return Err(AdminError::Unavailable("billing cost id mismatch".into()));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Billing response".into(),
                )),
            }
        })
    }

    fn get_billing_statement<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BillingInvoice>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AdminError::Invalid("record id is required".into()));
            }
            match self.get_record(RecordKind::BillingStatement, id).await? {
                None => Ok(None),
                Some(RecordDetail::BillingStatement(row)) => {
                    if row.id != id {
                        return Err(AdminError::Unavailable("billing statement id mismatch".into()));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Billing response".into(),
                )),
            }
        })
    }

    fn get_billing_line<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BillingLine>> {
        Box::pin(async move {
            match self.get_record(RecordKind::BillingLine, id).await? {
                None => Ok(None),
                Some(RecordDetail::BillingLine(row)) => {
                    if row.id != id {
                        return Err(AdminError::Unavailable("billing line id mismatch".into()));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Billing response".into(),
                )),
            }
        })
    }

    fn get_billing_source<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BillingSource>> {
        Box::pin(async move {
            match self.get_record(RecordKind::BillingSource, id).await? {
                None => Ok(None),
                Some(RecordDetail::BillingSource(row)) => {
                    if row.id != id {
                        return Err(AdminError::Unavailable("billing source id mismatch".into()));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Billing response".into(),
                )),
            }
        })
    }

    fn record_billing_cost<'a>(
        &'a self,
        _draft: &'a BillingCostDraft,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, BillingChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "billing cost record is not available in this workspace.".into(),
            ))
        })
    }

    fn delete_billing_cost<'a>(
        &'a self,
        _cost_id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, BillingChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "billing cost delete is not available in this workspace.".into(),
            ))
        })
    }

    fn complete_billing_costs<'a>(
        &'a self,
        _period_id: &'a str,
        _complete: bool,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, BillingChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "billing cost review complete is not available in this workspace.".into(),
            ))
        })
    }

    fn get_technology_workspace<'a>(&'a self) -> Fut<'a, TechnologyWorkspace> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "technology workspace read is not available in this workspace.".into(),
            ))
        })
    }

    fn get_directory_work<'a>(&'a self) -> Fut<'a, DirectoryWork> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "directory work read is not available in this workspace.".into(),
            ))
        })
    }

    fn get_admin_entry_choices<'a>(&'a self) -> Fut<'a, Vec<AdminEntryChoice>> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "admin entry read is not available in this workspace.".into(),
            ))
        })
    }

    fn work_role_choices<'a>(&'a self, _company_id: &'a str) -> Fut<'a, WorkRoleChoices> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "work role read is not available in this workspace.".into(),
            ))
        })
    }

    fn select_work_role<'a>(
        &'a self,
        _company_id: &'a str,
        _assignment_id: &'a str,
        _assignment_version: i64,
        _revision: i64,
    ) -> Fut<'a, WorkRoleSelected> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "work role selection is not available in this workspace.".into(),
            ))
        })
    }

    fn get_technology_organization<'a>(&'a self) -> Fut<'a, TechnologyOrganizationWorkspace> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "technology organization read is not available in this workspace.".into(),
            ))
        })
    }

    fn get_person<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<TechnologyOrganizationPerson>> {
        Box::pin(async move {
            match self.get_record(RecordKind::Person, id).await? {
                None => Ok(None),
                Some(RecordDetail::Person(row)) => {
                    if row.person_id != id {
                        return Err(AdminError::Unavailable("person id mismatch".into()));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in technology organization response".into(),
                )),
            }
        })
    }

    fn preview_provisioning<'a>(
        &'a self,
        _draft: &'a ProvisioningDraft,
        _key: &'a str,
    ) -> Fut<'a, ProvisioningPreview> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "provisioning preview is not available in this workspace.".into(),
            ))
        })
    }

    fn apply_provisioning<'a>(
        &'a self,
        _draft: &'a ProvisioningDraft,
        _preview_token: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ProvisioningChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "provisioning apply is not available in this workspace.".into(),
            ))
        })
    }

    fn retry_provisioning<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, ProvisioningChange> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "provisioning retry is not available in this workspace.".into(),
            ))
        })
    }

    fn preview_field_sync<'a>(
        &'a self,
        _draft: &'a FieldSyncDraft,
        _key: &'a str,
    ) -> Fut<'a, FieldSyncPreview> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "field sync preview is not available in this workspace.".into(),
            ))
        })
    }

    fn sync_fields<'a>(
        &'a self,
        _draft: &'a FieldSyncDraft,
        _preview_token: &'a str,
        _key: &'a str,
    ) -> Fut<'a, FieldSyncReceipt> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "field sync is not available in this workspace.".into(),
            ))
        })
    }

    fn get_executive_usage<'a>(&'a self, _month: &'a str) -> Fut<'a, ExecutiveUsage> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "executive usage is not available in this workspace.".into(),
            ))
        })
    }

    fn get_feedback_workspace<'a>(&'a self) -> Fut<'a, FeedbackWorkspace> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "beta feedback settings read is not available in this workspace.".into(),
            ))
        })
    }

    fn create_feedback<'a>(&'a self, _body: &'a str, _key: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "beta feedback send is not available in this workspace.".into(),
            ))
        })
    }

    fn get_usage_item<'a>(&'a self, month: &'a str, id: &'a str) -> Fut<'a, Option<UsageItem>> {
        Box::pin(async move {
            match self.get_record(RecordKind::UsageItem, id).await? {
                None => Ok(None),
                Some(RecordDetail::UsageItem(row)) => {
                    if row.period != month {
                        return Err(AdminError::Unavailable(
                            "usage item month mismatch".into(),
                        ));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Usage response".into(),
                )),
            }
        })
    }

    fn get_usage_group<'a>(&'a self, month: &'a str, id: &'a str) -> Fut<'a, Option<UsageGroup>> {
        Box::pin(async move {
            match self.get_record(RecordKind::UsageGroup, id).await? {
                None => Ok(None),
                Some(RecordDetail::UsageGroup(row)) => {
                    if row.period != month {
                        return Err(AdminError::Unavailable(
                            "usage group month mismatch".into(),
                        ));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Usage response".into(),
                )),
            }
        })
    }

    fn get_readiness_workspace<'a>(&'a self) -> Fut<'a, ReadinessWorkspace> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "business readiness is not available in this workspace.".into(),
            ))
        })
    }

    fn submit_readiness_release<'a>(
        &'a self,
        _draft: &'a ReadinessSubmitDraft,
        _key: &'a str,
    ) -> Fut<'a, ReadinessSubmitReceipt> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "release submission is not available in this workspace.".into(),
            ))
        })
    }

    fn review_readiness_release<'a>(
        &'a self,
        _id: &'a str,
        _draft: &'a ReadinessReviewDraft,
        _key: &'a str,
    ) -> Fut<'a, ReadinessReviewReceipt> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "release review is not available in this workspace.".into(),
            ))
        })
    }

    fn revoke_readiness_release<'a>(
        &'a self,
        _id: &'a str,
        _draft: &'a ReadinessRevokeDraft,
        _key: &'a str,
    ) -> Fut<'a, ReadinessRevokeReceipt> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "release revocation is not available in this workspace.".into(),
            ))
        })
    }

    fn get_operations_workspace<'a>(&'a self) -> Fut<'a, OperationsWorkspace> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "platform operations are not available in this workspace.".into(),
            ))
        })
    }

    fn get_platform_provision<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<PlatformProvisionRow>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AdminError::Invalid("record id is required".into()));
            }
            match self.get_record(RecordKind::PlatformProvision, id).await? {
                None => Ok(None),
                Some(RecordDetail::PlatformProvision(row)) => {
                    if row.id != id {
                        return Err(AdminError::Unavailable(
                            "platform provision id mismatch".into(),
                        ));
                    }
                    Ok(Some(row))
                }
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Platform operations response".into(),
                )),
            }
        })
    }

    fn provision_holding<'a>(
        &'a self,
        _draft: &'a ProvisionHoldingDraft,
        _key: &'a str,
    ) -> Fut<'a, ProvisionHoldingResult> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "holding provisioning is not available in this workspace.".into(),
            ))
        })
    }

    fn recover_dead_letter<'a>(
        &'a self,
        _draft: &'a RecoverDeadLetterDraft,
        _key: &'a str,
    ) -> Fut<'a, RecoverDeadLetterResult> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "dead letter recovery is not available in this workspace.".into(),
            ))
        })
    }

    fn run_holding_migration<'a>(
        &'a self,
        _draft: &'a RunMigrationDraft,
        _key: &'a str,
    ) -> Fut<'a, RunMigrationResult> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "holding migration is not available in this workspace.".into(),
            ))
        })
    }

    fn get_commercial_companies<'a>(&'a self) -> Fut<'a, CommercialCompanies> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "commercial companies read is not available in this workspace.".into(),
            ))
        })
    }

    fn get_commercial_packages<'a>(
        &'a self,
        _holding_id: &'a str,
        _company_id: &'a str,
    ) -> Fut<'a, CommercialPackagesOverview> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "commercial packages read is not available in this workspace.".into(),
            ))
        })
    }

    fn preview_commercial_packages<'a>(
        &'a self,
        _holding_id: &'a str,
        _draft: &'a CommercialPackageBatchDraft,
        _key: &'a str,
    ) -> Fut<'a, CommercialPackagesPreview> {
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "commercial packages preview is not available in this workspace.".into(),
            ))
        })
    }
}

pub struct HttpAdminPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
    seen: Mutex<Option<Access>>,
    sent: Mutex<std::collections::BTreeMap<(String, String), (String, Value)>>,
}

impl<T: Transport> HttpAdminPort<T> {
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
            seen: Mutex::new(None),
            sent: Mutex::new(std::collections::BTreeMap::new()),
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        let before =
            ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref());
        self.context = Some(context);
        if before
            != ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref())
        {
            self.seen = Mutex::new(None);
        }
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        let before =
            ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref());
        self.context_user =
            if !user_id.is_empty()
                && user_id.len() <= 256
                && user_id.chars().all(|ch| (' '..='~').contains(&ch))
            {
                Some(user_id)
            } else {
                None
            };
        if before
            != ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref())
        {
            self.seen = Mutex::new(None);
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
                "x-erpx-context-record",
                "x-erpx-requested-company",
            ],
        );
        scoped_headers(&base, self.context.as_ref(), self.context_user.as_deref())
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/agents{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn iam_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/iam/assignments{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn iam_roles_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/iam/roles{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn brand_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/brand{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn billing_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/billing{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn technology_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/technology{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn directory_operations_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/iam/directory-operations{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn people_access_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/people/access",
            self.base,
            escape(&self.slug)
        )
    }

    fn readiness_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/business-readiness/releases{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn beta_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/beta{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn platform_url(&self, suffix: &str) -> String {
        format!("{}/api/v1/platform{}", self.base, suffix)
    }

    fn account_switcher_url(&self) -> String {
        format!("{}/api/v1/account/switcher-context", self.base)
    }

    fn iam_user_url(&self, user_id: &str, suffix: &str) -> String {
        format!(
            "{}/api/v1/platform/iam/users/{}{}",
            self.base,
            escape(user_id),
            suffix
        )
    }

    fn account_invitations_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/account/invitations",
            self.base,
            escape(&self.slug)
        )
    }

    fn people_directory_url(&self, person_id: &str, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/people/directory/{}{}",
            self.base,
            escape(&self.slug),
            escape(person_id),
            suffix
        )
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        self.send_url(&self.url(suffix))
    }

    fn send_url(&self, url: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(url, &self.send_headers())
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

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, AdminError> {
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

    fn capture_access(&self, url: &str, body: &str) {
        let agents = self.url("");
        let iam = self.iam_url("");
        let technology = self.technology_url("");
        let agents_prefix = format!("{agents}/");
        let iam_prefix = format!("{iam}/");
        let technology_prefix = format!("{technology}/");
        if !(url == agents
            || url.starts_with(&agents_prefix)
            || url == iam
            || url.starts_with(&iam_prefix)
            || url == technology
            || url.starts_with(&technology_prefix))
        {
            return;
        }
        self.capture_body(body);
    }

    fn capture_body(&self, body: &str) {
        if let Some(access) = access_of_body(body) {
            if let Ok(mut slot) = self.seen.lock() {
                *slot = Some(access);
            }
        }
    }

    fn clear_access(&self) {
        if let Ok(mut slot) = self.seen.lock() {
            *slot = None;
        }
    }

    fn expected_company(&self) -> Option<&str> {
        self.context.as_ref().map(|context| context.company())
    }

    fn check_record(&self, id: &str, missing: &str) -> Result<(), AdminError> {
        if id.is_empty() {
            return Err(AdminError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn governance_workspace(&self) -> Result<GovernanceWorkspace, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        let reply = match self.send("") {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        match governance_of(&data, self.expected_company()) {
            Ok(workspace) => {
                self.capture_body(&reply.body);
                Ok(workspace)
            }
            Err(error) => {
                self.clear_access();
                Err(error)
            }
        }
    }

    fn iam_workspace(&self) -> Result<IamWorkspace, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        let reply = match self.send_url(&self.iam_url("")) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        match iam_workspace_of(
            &data,
            self.expected_company(),
            self.context.as_ref().map(|context| context.assignment()),
            self.context_user.as_deref(),
        ) {
            Ok(workspace) => {
                self.capture_body(&reply.body);
                Ok(workspace)
            }
            Err(error) => {
                self.clear_access();
                Err(error)
            }
        }
    }

    fn iam_group(&self, id: &str) -> Result<Option<IamGroup>, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        let reply = match self.send_url(&self.iam_url("")) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        match iam_group_in(&data, self.expected_company(), id) {
            Ok(group) => {
                self.capture_body(&reply.body);
                Ok(group)
            }
            Err(error) => {
                self.clear_access();
                Err(error)
            }
        }
    }

    fn technology_workspace(&self) -> Result<TechnologyWorkspace, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        let company = self
            .expected_company()
            .filter(|value| text(value, 200))
            .ok_or_else(|| {
                AdminError::Invalid(
                    "Company context is required for technology workspace.".into(),
                )
            })?
            .to_owned();
        let reply = match self.send_url(&self.technology_url("")) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        match technology_workspace_of(&data, &company) {
            Ok(workspace) => {
                self.capture_body(&reply.body);
                Ok(workspace)
            }
            Err(error) => {
                self.clear_access();
                Err(error)
            }
        }
    }

    fn directory_work(&self) -> Result<DirectoryWork, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        self.expected_company()
            .filter(|value| text(value, 200))
            .ok_or_else(|| {
                AdminError::Invalid("Company context is required for directory work.".into())
            })?;
        let reply = match self.send_url(&self.directory_operations_url("")) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        directory_work_of(&data)
    }

    fn admin_entry_choices(&self) -> Result<Vec<AdminEntryChoice>, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        if self
            .context_user
            .as_deref()
            .filter(|value| !value.is_empty())
            .is_none()
        {
            return Err(AdminError::Invalid(
                "Authenticated user context is required for admin entry choices.".into(),
            ));
        }
        let reply = match self.send_url(&self.account_switcher_url()) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        admin_entry_choices_of(&data, self.context_user.as_deref())
    }

    fn roles_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/assignments/active",
            self.base,
            escape(&self.slug)
        )
    }

    fn role_headers(&self, company_id: &str, mutation: bool) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .send_headers()
            .into_iter()
            .filter(|(name, _)| {
                !name.to_ascii_lowercase().starts_with("x-erpx-context-")
                    && !name.to_ascii_lowercase().starts_with("x-erpx-workspace-")
                    && !name.eq_ignore_ascii_case("x-erpx-requested-company")
                    && !name.eq_ignore_ascii_case("content-type")
                    && !name.eq_ignore_ascii_case("origin")
            })
            .collect();
        out.push(("x-erpx-context-company".to_owned(), company_id.to_owned()));
        out.push((
            "x-erpx-requested-company".to_owned(),
            company_id.to_owned(),
        ));
        if mutation {
            out.push(("content-type".to_owned(), "application/json".to_owned()));
            if let Some(origin) = self.role_origin() {
                out.push(("origin".to_owned(), origin));
            }
        }
        out
    }

    fn role_origin(&self) -> Option<String> {
        let (scheme, rest) = self.base.split_once("://")?;
        if scheme.is_empty() {
            return None;
        }
        let authority = rest.split('/').next()?;
        if authority.is_empty() {
            None
        } else {
            Some(format!("{scheme}://{authority}"))
        }
    }

    fn check_role_company(&self, company_id: &str) -> Result<(), AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        if !work_role_id_ok(company_id) {
            return Err(AdminError::Invalid("company id is required".into()));
        }
        Ok(())
    }

    fn role_reply(
        &self,
        reply: Result<TransportResponse, String>,
    ) -> Result<TransportResponse, AdminError> {
        let reply = reply.map_err(|message| FetchError::Transport(message).into_error())?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }

    fn get_work_roles(&self, company_id: &str) -> Result<TransportResponse, AdminError> {
        self.check_role_company(company_id)?;
        let reply = self
            .transport
            .get(&self.roles_url(), &self.role_headers(company_id, false));
        self.role_reply(reply)
    }

    fn post_work_role(
        &self,
        company_id: &str,
        body: &str,
    ) -> Result<TransportResponse, AdminError> {
        self.check_role_company(company_id)?;
        let reply = self
            .transport
            .post(&self.roles_url(), &self.role_headers(company_id, true), body);
        self.role_reply(reply)
    }

    fn technology_organization(&self) -> Result<TechnologyOrganizationWorkspace, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        let company = self
            .expected_company()
            .filter(|value| text(value, 200))
            .ok_or_else(|| {
                AdminError::Invalid(
                    "Company context is required for technology organization.".into(),
                )
            })?
            .to_owned();
        let actor = self.context_user.clone().ok_or_else(|| {
            AdminError::Invalid(
                "Authenticated user context is required for technology organization.".into(),
            )
        })?;
        let reply = match self.send_url(&self.people_access_url()) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        match technology_organization_of(&data, &company, Some(actor.as_str())) {
            Ok(workspace) => {
                self.capture_body(&reply.body);
                Ok(workspace)
            }
            Err(error) => {
                self.clear_access();
                Err(error)
            }
        }
    }

    fn brand_workspace(&self) -> Result<BrandWorkspace, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        let reply = match self.send_url(&self.brand_url("")) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        brand_workspace_of(&data, self.expected_company())
    }

    fn billing_data(&self) -> Result<(Value, bool, String), AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        let reply = match self.send_url(&self.billing_url("")) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| AdminError::Unavailable(error.to_string()))?;
        let data = root
            .get("data")
            .cloned()
            .ok_or_else(|| AdminError::Unavailable("missing data envelope".into()))?;
        let (can_manage, holding_id) = billing_context(&root).ok_or_else(|| {
            AdminError::Unavailable("malformed billing workspace context".into())
        })?;
        Ok((data, can_manage, holding_id))
    }

    fn billing_workspace(&self) -> Result<BillingWorkspace, AdminError> {
        let (data, can_manage, holding_id) = self.billing_data()?;
        billing_workspace_of(&data, can_manage, &holding_id)
    }

    fn feedback_workspace(&self) -> Result<FeedbackWorkspace, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        let reply = match self.send_url(&self.beta_url("/settings")) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        feedback_workspace_of(&data)
    }

    fn executive_usage(&self, month: &str) -> Result<ExecutiveUsage, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        if !usage_month_ok(month) {
            return Err(AdminError::Invalid(
                "Use a UTC month as YYYY-MM.".into(),
            ));
        }
        let company = self
            .expected_company()
            .filter(|value| usage_company_ok(value))
            .ok_or_else(|| {
                AdminError::Invalid("Company context is required for executive usage.".into())
            })?;
        let url = format!(
            "{}?month={}",
            self.platform_url("/usage/executive"),
            escape(month)
        );
        let reply = match self.send_url(&url) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        executive_usage_of(&reply.body, company, month)
    }

    fn usage_report(&self, month: &str) -> Result<UsageReport, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        if !usage_month_ok(month) {
            return Err(AdminError::Invalid("Use a UTC month as YYYY-MM.".into()));
        }
        let url = format!(
            "{}?month={}",
            self.platform_url("/billing/usage"),
            escape(month)
        );
        let reply = match self.send_url(&url) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        usage_report_of(&data, month)
    }

    fn readiness_workspace(&self) -> Result<ReadinessWorkspace, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        let reply = match self.send_url(&self.readiness_url("")) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| AdminError::Unavailable(error.to_string()))?;
        let data = root
            .get("data")
            .cloned()
            .ok_or_else(|| AdminError::Unavailable("missing data envelope".into()))?;
        let (can_submit, permissions, current_user_id) = readiness_context_flags(&root)
            .ok_or_else(|| AdminError::Unavailable("malformed readiness context".into()))?;
        readiness_workspace_of(&data, can_submit, permissions, current_user_id)
    }

    fn operations_workspace(&self) -> Result<OperationsWorkspace, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        let reply = match self.send_url(&self.platform_url("/operations")) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        operations_workspace_of(&data)
    }

    fn commercial_checked(&self) -> Result<(), AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        if self.context.is_some() {
            return Err(AdminError::Forbidden);
        }
        Ok(())
    }

    fn commercial_companies(&self) -> Result<CommercialCompanies, AdminError> {
        self.commercial_checked()?;
        let reply = match self.send_url(&self.platform_url("/commercial")) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        commercial_companies_of(&data)
    }

    fn commercial_packages(
        &self,
        holding_id: &str,
        company_id: &str,
    ) -> Result<CommercialPackagesOverview, AdminError> {
        self.commercial_checked()?;
        if !text(holding_id, COMMERCIAL_ID_LIMIT) || !text(company_id, COMMERCIAL_ID_LIMIT) {
            return Err(AdminError::Invalid(
                "Select one Holding and Company for Company packages.".into(),
            ));
        }
        let url = format!(
            "{}?holdingId={}&companyId={}",
            self.platform_url("/commercial/packages"),
            escape(holding_id),
            escape(company_id)
        );
        let reply = match self.send_url(&url) {
            Ok(reply) => reply,
            Err(error) => return Err(error.into_error()),
        };
        let data = data_of(&reply.body)?;
        commercial_packages_overview_of(&data, company_id)
    }

    fn post_command(&self, body: &Value, key: &str) -> Result<Value, AdminError> {
        self.post_to(&self.url(""), body, key, false)
    }

    fn iam_user_versioned(
        &self,
        action: IamUserAction,
        user_id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<IamUserChange, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        let user_id = iam_user_id_of(user_id)?;
        if !(1..=IAM_VERSION_LIMIT).contains(&expected_version) {
            return Err(AdminError::Invalid(
                "member version must be positive".into(),
            ));
        }
        let reason = reason.trim();
        if !(3..=IAM_REASON_LIMIT).contains(&reason.encode_utf16().count())
            || reason.chars().any(char::is_control)
        {
            return Err(AdminError::Invalid(
                "Provide an IAM user access reason.".into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(AdminError::Invalid("valid command key is required".into()));
        }
        let body = serde_json::json!({
            "expectedVersion": expected_version,
            "reason": reason,
        });
        let url = self.iam_user_url(user_id, &format!("/{}", action.as_str()));
        let data = self.post_to(&url, &body, key, true)?;
        iam_user_change_of(&data, action, user_id, key)
    }

    fn provisioning_body(
        &self,
        draft: &ProvisioningDraft,
        preview_token: Option<&str>,
        key: &str,
    ) -> Result<Value, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        if draft.engagement_ids.is_empty()
            || draft.engagement_ids.len() > TECH_ENGAGEMENT_LIMIT
            || draft
                .engagement_ids
                .iter()
                .any(|id| !text(id, TECH_ID_LIMIT))
        {
            return Err(AdminError::Invalid(
                "choose between 1 and 100 engagement ids".into(),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        if !draft
            .engagement_ids
            .iter()
            .all(|id| seen.insert(id.as_str()))
        {
            return Err(AdminError::Invalid(
                "engagement ids must be unique".into(),
            ));
        }
        if !matches!(draft.source_kind.as_str(), "position" | "supplemental") {
            return Err(AdminError::Invalid(
                "source kind must be position or supplemental".into(),
            ));
        }
        if let Some(package_id) = &draft.package_id {
            if !text(package_id, TECH_ID_LIMIT) {
                return Err(AdminError::Invalid("package id is invalid".into()));
            }
        }
        if let Some(revision) = draft.revision {
            if revision < 1 {
                return Err(AdminError::Invalid(
                    "package revision must be positive".into(),
                ));
            }
        }
        if draft.source_kind == "supplemental"
            && (draft.package_id.is_none() || draft.revision.is_none())
        {
            return Err(AdminError::Invalid(
                "supplemental provisioning needs a package and revision".into(),
            ));
        }
        if draft.exclude.len() > TECH_EXCLUDE_LIMIT
            || draft.exclude.iter().any(|item| {
                item.is_empty() || item.chars().count() > TECH_EXCLUDE_CHARS
            })
        {
            return Err(AdminError::Invalid("excluded resources are invalid".into()));
        }
        if draft.valid_until < 1 {
            return Err(AdminError::Invalid(
                "provisioning expiry must be positive".into(),
            ));
        }
        if draft.revoke_application_ids.len() > TECH_REVOKE_LIMIT
            || draft
                .revoke_application_ids
                .iter()
                .any(|id| !text(id, TECH_ID_LIMIT))
        {
            return Err(AdminError::Invalid(
                "revoke application ids are invalid".into(),
            ));
        }
        if draft.revoke_only && draft.revoke_application_ids.is_empty() {
            return Err(AdminError::Invalid(
                "revoke-only provisioning needs at least one application".into(),
            ));
        }
        let reason = draft.reason.trim();
        if !(3..=TECH_REASON_LIMIT).contains(&reason.chars().count()) {
            return Err(AdminError::Invalid(
                "Provide a provisioning reason.".into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(AdminError::Invalid("valid command key is required".into()));
        }
        let mut body = serde_json::json!({
            "engagementIds": draft.engagement_ids,
            "sourceKind": draft.source_kind,
            "packageId": draft.package_id,
            "revision": draft.revision,
            "exclude": draft.exclude,
            "validUntil": draft.valid_until,
            "restoreAccess": draft.restore_access,
            "revokeOnly": draft.revoke_only,
            "revokeApplicationIds": draft.revoke_application_ids,
            "reason": reason,
        });
        if let Some(token) = preview_token {
            let valid = token.chars().count() == 64
                && token
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
            if !valid {
                return Err(AdminError::Invalid(
                    "valid preview token is required".into(),
                ));
            }
            body["previewToken"] = Value::String(token.to_owned());
        }
        Ok(body)
    }

    fn field_sync_body(
        &self,
        draft: &FieldSyncDraft,
        preview_token: Option<&str>,
        key: &str,
    ) -> Result<Value, AdminError> {
        if self.slug.is_empty() {
            return Err(AdminError::Invalid("holding slug is required".into()));
        }
        if !text(&draft.connection_id, TECH_ID_LIMIT) {
            return Err(AdminError::Invalid(
                "directory connection id is required".into(),
            ));
        }
        if !text(&draft.person_id, TECH_ID_LIMIT) {
            return Err(AdminError::Invalid("person id is required".into()));
        }
        let reason = draft.reason.trim();
        if !(3..=TECH_REASON_LIMIT).contains(&reason.chars().count()) {
            return Err(AdminError::Invalid("Provide a field sync reason.".into()));
        }
        if !valid_command_key(key) {
            return Err(AdminError::Invalid("valid command key is required".into()));
        }
        let mut body = serde_json::json!({
            "connectionId": draft.connection_id,
            "personId": draft.person_id,
            "direction": draft.direction.as_str(),
            "reason": reason,
        });
        if let Some(token) = preview_token {
            let valid = token.chars().count() == 64
                && token
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
            if !valid {
                return Err(AdminError::Invalid(
                    "valid preview token is required".into(),
                ));
            }
            body["previewToken"] = Value::String(token.to_owned());
        }
        Ok(body)
    }

    fn bind_key(&self, url: &str, body: &Value, key: &str) -> Result<(), AdminError> {
        if !valid_command_key(key) {
            return Err(AdminError::Invalid("valid command key is required".into()));
        }
        let scope =
            ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref());
        let mut sent = self.sent.lock().map_err(|_| {
            AdminError::Unavailable("command key ledger unavailable".into())
        })?;
        match sent.entry((scope, key.to_owned())) {
            std::collections::btree_map::Entry::Occupied(entry) => {
                let (seen_url, seen_body) = entry.get();
                if seen_url.as_str() == url && seen_body == body {
                    Ok(())
                } else {
                    Err(AdminError::Conflict(
                        "This command key belongs to a different request.".into(),
                    ))
                }
            }
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert((url.to_owned(), body.clone()));
                Ok(())
            }
        }
    }

    fn release_key(&self, key: &str) {
        let scope =
            ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref());
        if let Ok(mut sent) = self.sent.lock() {
            sent.remove(&(scope, key.to_owned()));
        }
    }

    fn post_to(
        &self,
        url: &str,
        body: &Value,
        key: &str,
        json_body: bool,
    ) -> Result<Value, AdminError> {
        self.bind_key(url, body, key)?;
        let mut headers: Vec<(String, String)> = self
            .send_headers()
            .into_iter()
            .filter(|(name, _)| {
                !name.eq_ignore_ascii_case("idempotency-key")
                    && (!json_body || !name.eq_ignore_ascii_case("content-type"))
            })
            .collect();
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        if json_body {
            headers.push(("content-type".to_owned(), "application/json".to_owned()));
        }
        let reply = self
            .transport
            .post(url, &headers, &body.to_string())
            .map_err(FetchError::Transport)
            .map_err(|error| error.into_error())?;
        if !(200..300).contains(&reply.status) {
            let status = reply.status;
            if (400..500).contains(&status) {
                self.release_key(key);
            }
            return Err(FetchError::Http {
                status,
                code: error_code(&reply.body),
                message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
            }
            .into_error());
        }
        self.capture_access(url, &reply.body);
        data_of(&reply.body)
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
    fn into_error(self) -> AdminError {
        match self {
            Self::Transport(message) => AdminError::Unavailable(message),
            Self::Invalid(message) => AdminError::Invalid(message),
            Self::Http {
                status, message, ..
            } => match status {
                401 => AdminError::Unauthorized,
                403 => AdminError::Forbidden,
                404 => AdminError::NotFound,
                409 => AdminError::Conflict(message),
                400 | 422 => AdminError::Invalid(message),
                _ => AdminError::Unavailable(message),
            },
        }
    }
}

impl<T: Transport + Send + Sync> AdminPort for HttpAdminPort<T> {
    fn get_record<'a>(&'a self, kind: RecordKind, id: &'a str) -> Fut<'a, Option<RecordDetail>> {
        Box::pin(async move {
            if kind == RecordKind::IamGroup {
                self.check_record(id, "record id is required")?;
                return Ok(self.iam_group(id)?.map(RecordDetail::IamGroup));
            }
            if kind == RecordKind::IamAssignment {
                self.check_record(id, "record id is required")?;
                let workspace = self.iam_workspace()?;
                return Ok(workspace
                    .assignments
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(RecordDetail::IamAssignment));
            }
            if kind.governance_kind() {
                self.check_record(id, "record id is required")?;
                let workspace = self.governance_workspace()?;
                return Ok(match kind {
                    RecordKind::AgentPool => workspace
                        .pools
                        .into_iter()
                        .find(|row| row.id == id)
                        .map(RecordDetail::Pool),
                    RecordKind::AgentAssignment => workspace
                        .assignments
                        .into_iter()
                        .find(|row| row.id == id)
                        .map(RecordDetail::Assignment),
                    RecordKind::AgentVersion => workspace
                        .versions
                        .into_iter()
                        .find(|row| row.id == id)
                        .map(RecordDetail::Version),
                    _ => {
                        return Err(AdminError::Unavailable(
                            "record kind mismatch in Agent governance response".into(),
                        ));
                    }
                });
            }
            if kind.brand_kind() {
                self.check_record(id, "record id is required")?;
                let workspace = self.brand_workspace()?;
                return Ok(match kind {
                    RecordKind::BrandDraft => workspace
                        .drafts
                        .into_iter()
                        .find(|row| row.id == id)
                        .map(RecordDetail::BrandDraft),
                    RecordKind::BrandVersion => workspace
                        .versions
                        .into_iter()
                        .find(|row| row.id == id)
                        .map(RecordDetail::BrandVersion),
                    _ => {
                        return Err(AdminError::Unavailable(
                            "record kind mismatch in Brand identity response".into(),
                        ));
                    }
                });
            }
            if kind.billing_kind() {
                self.check_record(id, "record id is required")?;
                if kind == RecordKind::BillingSource {
                    let workspace = self.billing_workspace()?;
                    let holding_id = workspace
                        .account
                        .as_ref()
                        .map(|account| account.holding_id.as_str())
                        .ok_or_else(|| {
                            AdminError::Unavailable(
                                "billing source holding context is required".into(),
                            )
                        })?;
                    let url = self.platform_url(&format!(
                        "/billing/target?holdingId={}",
                        escape(holding_id)
                    ));
                    let reply = match self.send_url(&url) {
                        Ok(reply) => reply,
                        Err(error) => return Err(error.into_error()),
                    };
                    let data = data_of(&reply.body)?;
                    return Ok(billing_source_in(&data, id, holding_id)?
                        .map(RecordDetail::BillingSource));
                }
                if kind == RecordKind::BillingLine {
                    let (data, can_manage, holding_id) = self.billing_data()?;
                    billing_workspace_of(&data, can_manage, &holding_id)?;
                    return Ok(billing_line_in(&data, id)?.map(RecordDetail::BillingLine));
                }
                let workspace = self.billing_workspace()?;
                return Ok(match kind {
                    RecordKind::BillingCost => workspace
                        .costs
                        .into_iter()
                        .find(|row| row.id == id)
                        .map(RecordDetail::BillingCost),
                    RecordKind::BillingStatement => workspace
                        .invoices
                        .into_iter()
                        .find(|row| row.id == id)
                        .map(RecordDetail::BillingStatement),
                    _ => {
                        return Err(AdminError::Unavailable(
                            "record kind mismatch in Billing response".into(),
                        ));
                    }
                });
            }
            if kind == RecordKind::PlatformProvision {
                self.check_record(id, "record id is required")?;
                let workspace = self.operations_workspace()?;
                return Ok(workspace
                    .provision_rows
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(RecordDetail::PlatformProvision));
            }
            if kind == RecordKind::Person {
                self.check_record(id, "record id is required")?;
                let workspace = self.technology_organization()?;
                let mut rows = workspace
                    .people
                    .into_iter()
                    .filter(|row| row.person_id == id);
                let first = rows.next();
                if rows.next().is_some() {
                    return Err(AdminError::Unavailable(
                        "multiple engagements for person".into(),
                    ));
                }
                return Ok(first.map(RecordDetail::Person));
            }
            let Some(evidence) = kind.evidence_kind() else {
                return Err(AdminError::Unavailable(format!(
                    "{} record read is not available in this workspace.",
                    kind.as_str()
                )));
            };
            self.check_record(id, "record id is required")?;
            let suffix = format!("/evidence/{}/{}", escape(evidence), escape(id));
            let Some(reply) = self.get_opt(&suffix, &["AGENT_RECORD_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            if data.get("kind").and_then(Value::as_str) != Some(evidence) {
                return Err(AdminError::Unavailable(
                    "record kind mismatch in Agent evidence response".into(),
                ));
            }
            let row = data.get("record").ok_or_else(|| {
                AdminError::Unavailable("missing record in Agent evidence response".into())
            })?;
            match kind {
                RecordKind::AgentInvocation => {
                    let parsed = invocation_of(row).ok_or_else(|| {
                        AdminError::Unavailable("malformed invocation row".into())
                    })?;
                    if parsed.id != id {
                        return Err(AdminError::Unavailable("invocation id mismatch".into()));
                    }
                    company_check(
                        self.expected_company(),
                        std::iter::once(parsed.company_id.as_str()),
                        "company mismatch in Agent evidence response",
                    )?;
                    self.capture_body(&reply.body);
                    Ok(Some(RecordDetail::Invocation(parsed)))
                }
                RecordKind::AgentSession => {
                    let parsed = session_of(row)
                        .ok_or_else(|| AdminError::Unavailable("malformed session row".into()))?;
                    if parsed.id != id {
                        return Err(AdminError::Unavailable("session id mismatch".into()));
                    }
                    company_check(
                        self.expected_company(),
                        std::iter::once(parsed.company_id.as_str()),
                        "company mismatch in Agent evidence response",
                    )?;
                    self.capture_body(&reply.body);
                    Ok(Some(RecordDetail::Session(parsed)))
                }
                _ => Err(AdminError::Unavailable(format!(
                    "{} record read is not available in this workspace.",
                    kind.as_str()
                ))),
            }
        })
    }

    fn get_governance_workspace<'a>(&'a self) -> Fut<'a, GovernanceWorkspace> {
        Box::pin(async move { self.governance_workspace() })
    }

    fn get_evidence_workspace<'a>(&'a self) -> Fut<'a, EvidenceWorkspace> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let reply = match self.send("/evidence") {
                Ok(reply) => reply,
                Err(error) => return Err(error.into_error()),
            };
            let data = data_of(&reply.body)?;
            match workspace_of(&data, self.expected_company()) {
                Ok(workspace) => {
                    self.capture_body(&reply.body);
                    Ok(workspace)
                }
                Err(error) => {
                    self.clear_access();
                    Err(error)
                }
            }
        })
    }

    fn access<'a>(&'a self) -> Fut<'a, Access> {
        Box::pin(async move {
            Ok(self
                .seen
                .lock()
                .map(|slot| slot.clone().unwrap_or_default())
                .unwrap_or_default())
        })
    }

    fn change_session<'a>(
        &'a self,
        id: &'a str,
        action: SessionAction,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, SessionChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if id.is_empty() {
                return Err(AdminError::Invalid("session id is required".into()));
            }
            if expected_version < 1 {
                return Err(AdminError::Invalid(
                    "session version must be positive".into(),
                ));
            }
            let reason = reason.trim();
            if !(3..=3000).contains(&reason.encode_utf16().count()) {
                return Err(AdminError::Invalid(
                    "Provide a session change reason.".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "entity": "session",
                "id": id,
                "action": action.as_str(),
                "expectedVersion": expected_version,
                "reason": reason,
            });
            let url = format!(
                "{}/api/v1/holdings/{}/agents",
                self.base,
                escape(&self.slug)
            );
            let data = self.post_to(&url, &body, key, false)?;
            session_change_of(&data, id, action, expected_version)
        })
    }

    fn change_pool<'a>(
        &'a self,
        id: &'a str,
        action: PoolAction,
        expected_version: i64,
        user_ids: &'a [String],
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PoolChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if id.is_empty() {
                return Err(AdminError::Invalid("pool id is required".into()));
            }
            if expected_version < 1 {
                return Err(AdminError::Invalid(
                    "pool version must be positive".into(),
                ));
            }
            let reason = reason.trim();
            if !(3..=3000).contains(&reason.encode_utf16().count()) {
                return Err(AdminError::Invalid("Provide a pool change reason.".into()));
            }
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let mut body = serde_json::json!({
                "entity": "pool",
                "id": id,
                "action": action.as_str(),
                "expectedVersion": expected_version,
                "reason": reason,
            });
            if action == PoolAction::ReplaceMembers {
                if user_ids.is_empty() || user_ids.len() > 100 {
                    return Err(AdminError::Invalid(
                        "Choose 1 to 100 eligible pool members.".into(),
                    ));
                }
                let mut seen = std::collections::HashSet::new();
                let mut members = Vec::with_capacity(user_ids.len());
                for member in user_ids {
                    let member = member.trim();
                    if !text(member, 200) || !seen.insert(member.to_owned()) {
                        return Err(AdminError::Invalid(
                            "Choose an eligible pool member.".into(),
                        ));
                    }
                    members.push(member.to_owned());
                }
                body["userIds"] = serde_json::json!(members);
            }
            let data = self.post_command(&body, key)?;
            pool_change_of(&data, id, action, expected_version)
        })
    }

    fn create_pool<'a>(
        &'a self,
        name: &'a str,
        user_ids: &'a [String],
        key: &'a str,
    ) -> Fut<'a, PoolChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let name = name.trim();
            if !(2..=120).contains(&name.encode_utf16().count()) {
                return Err(AdminError::Invalid(
                    "Use an Agent pool name of 2 to 120 characters.".into(),
                ));
            }
            if user_ids.is_empty() || user_ids.len() > 100 {
                return Err(AdminError::Invalid(
                    "Choose 1 to 100 eligible pool members.".into(),
                ));
            }
            let mut seen = std::collections::HashSet::new();
            let mut members = Vec::with_capacity(user_ids.len());
            for member in user_ids {
                let member = member.trim();
                if !text(member, 200) || !seen.insert(member.to_owned()) {
                    return Err(AdminError::Invalid(
                        "Choose an eligible pool member.".into(),
                    ));
                }
                members.push(member.to_owned());
            }
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "entity": "pool",
                "name": name,
                "userIds": members,
            });
            let data = self.post_command(&body, key)?;
            pool_create_of(&data)
        })
    }

    fn change_assignment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, AssignmentChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if id.is_empty() {
                return Err(AdminError::Invalid("assignment id is required".into()));
            }
            if expected_version < 1 {
                return Err(AdminError::Invalid(
                    "assignment version must be positive".into(),
                ));
            }
            let reason = reason.trim();
            if !(3..=3000).contains(&reason.encode_utf16().count()) {
                return Err(AdminError::Invalid(
                    "Provide an assignment change reason.".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "entity": "assignment",
                "id": id,
                "action": "revoke",
                "expectedVersion": expected_version,
                "reason": reason,
            });
            let data = self.post_command(&body, key)?;
            assignment_change_of(&data, id, expected_version)
        })
    }

    fn change_version<'a>(
        &'a self,
        id: &'a str,
        action: VersionAction,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, VersionChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if id.is_empty() {
                return Err(AdminError::Invalid("version id is required".into()));
            }
            if expected_version < 1 {
                return Err(AdminError::Invalid(
                    "agent version must be positive".into(),
                ));
            }
            let reason = reason.trim();
            if !(3..=3000).contains(&reason.encode_utf16().count()) {
                return Err(AdminError::Invalid(
                    "Provide an agent version change reason.".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "entity": "version",
                "id": id,
                "action": action.as_str(),
                "expectedVersion": expected_version,
                "reason": reason,
            });
            let data = self.post_command(&body, key)?;
            version_change_of(&data, id, action, expected_version)
        })
    }

    fn create_agent<'a>(
        &'a self,
        name: &'a str,
        purpose: &'a str,
        key: &'a str,
    ) -> Fut<'a, AgentChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let name = name.trim();
            if !(2..=120).contains(&name.encode_utf16().count()) {
                return Err(AdminError::Invalid(
                    "Use an Agent name of 2 to 120 characters.".into(),
                ));
            }
            let purpose = purpose.trim();
            if !(3..=3000).contains(&purpose.encode_utf16().count()) {
                return Err(AdminError::Invalid("Provide an Agent purpose.".into()));
            }
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "entity": "agent",
                "name": name,
                "purpose": purpose,
            });
            let data = self.post_command(&body, key)?;
            agent_change_of(&data, "", "draft", 1)
        })
    }

    fn change_agent<'a>(
        &'a self,
        id: &'a str,
        action: AgentAction,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, AgentChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if id.is_empty() {
                return Err(AdminError::Invalid("agent id is required".into()));
            }
            if expected_version < 1 {
                return Err(AdminError::Invalid(
                    "agent version must be positive".into(),
                ));
            }
            let reason = reason.trim();
            if !(3..=3000).contains(&reason.encode_utf16().count()) {
                return Err(AdminError::Invalid(
                    "Provide an agent change reason.".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "entity": "agent",
                "id": id,
                "action": action.as_str(),
                "expectedVersion": expected_version,
                "reason": reason,
            });
            let data = self.post_command(&body, key)?;
            agent_change_of(&data, id, action.status(), expected_version.saturating_add(1))
        })
    }

    fn get_iam_workspace<'a>(&'a self) -> Fut<'a, IamWorkspace> {
        Box::pin(async move { self.iam_workspace() })
    }

    fn revoke_iam_assignment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, IamChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if id.is_empty() {
                return Err(AdminError::Invalid("assignment id is required".into()));
            }
            if !(1..=IAM_VERSION_LIMIT).contains(&expected_version) {
                return Err(AdminError::Invalid(
                    "assignment version must be positive".into(),
                ));
            }
            let reason = reason.trim();
            if !(3..=IAM_REASON_LIMIT).contains(&reason.encode_utf16().count())
                || reason.chars().any(char::is_control)
            {
                return Err(AdminError::Invalid(
                    "Provide an IAM assignment revoke reason.".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason,
            });
            let url = self.iam_url(&format!("/{}/revoke", escape(id)));
            let data = self.post_to(&url, &body, key, true)?;
            iam_change_of(&data, id, expected_version)
        })
    }

    fn suspend_iam_user<'a>(
        &'a self,
        user_id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, IamUserChange> {
        Box::pin(async move {
            self.iam_user_versioned(IamUserAction::Suspend, user_id, expected_version, reason, key)
        })
    }

    fn restore_iam_user<'a>(
        &'a self,
        user_id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, IamUserChange> {
        Box::pin(async move {
            self.iam_user_versioned(IamUserAction::Restore, user_id, expected_version, reason, key)
        })
    }

    fn revoke_iam_user_sessions<'a>(
        &'a self,
        user_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, IamUserChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let user_id = iam_user_id_of(user_id)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let url = self.iam_user_url(user_id, "/sessions");
            let data = self.post_to(&url, &serde_json::json!({}), key, true)?;
            iam_user_change_of(&data, IamUserAction::RevokeSessions, user_id, key)
        })
    }

    fn save_iam_role<'a>(
        &'a self,
        draft: &'a IamRoleDraft,
        key: &'a str,
    ) -> Fut<'a, IamRoleSaveReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let draft = iam_role_draft_checked(draft)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let mut body = serde_json::json!({
                "name": draft.name,
                "expectedVersion": draft.expected_version,
                "permissions": draft.permissions,
                "grantablePermissions": draft.grantable_permissions,
                "scopes": draft.scopes,
                "reason": draft.reason,
            });
            if let Some(id) = &draft.id {
                body["id"] = serde_json::json!(id);
            }
            let data = self.post_to(&self.iam_roles_url(""), &body, key, true)?;
            iam_role_save_receipt_of(&data, &draft, key)
        })
    }

    fn decide_iam_review<'a>(
        &'a self,
        review_id: &'a str,
        draft: &'a IamReviewDraft,
        key: &'a str,
    ) -> Fut<'a, IamReviewReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let review_id = iam_user_id_of(review_id)?;
            let draft = iam_review_draft_checked(draft)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "expectedVersion": draft.expected_version,
                "decision": draft.decision.as_str(),
                "reason": draft.reason,
            });
            let url = format!(
                "{}/api/v1/holdings/{}/iam/reviews/{}/decide",
                self.base,
                escape(&self.slug),
                escape(review_id)
            );
            let data = self.post_to(&url, &body, key, true)?;
            iam_review_receipt_of(&data, review_id, draft.decision)
        })
    }

    fn get_account_invitations<'a>(&'a self) -> Fut<'a, Vec<AccountInvitation>> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let reply = self
                .send_url(&self.account_invitations_url())
                .map_err(|error| error.into_error())?;
            account_invitations_of(&reply.body)
        })
    }

    fn invite_person<'a>(
        &'a self,
        person_id: &'a str,
        draft: &'a InviteDraft,
        key: &'a str,
    ) -> Fut<'a, InviteReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let person_id = invitation_id_of(person_id)?;
            let draft = invite_draft_checked(draft)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "role": draft.role,
                "scope": draft.scope,
                "expiresAt": draft.expires_at,
            });
            let url = self.people_directory_url(person_id, "/invite");
            let data = self.post_to(&url, &body, key, true)?;
            invite_receipt_of(&data)
        })
    }

    fn retry_invitation<'a>(
        &'a self,
        person_id: &'a str,
        invitation_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, InvitationReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let person_id = invitation_id_of(person_id)?;
            let invitation_id = invitation_id_of(invitation_id)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let suffix = format!("/invitations/{}/retry", escape(invitation_id));
            let url = self.people_directory_url(person_id, &suffix);
            let data = self.post_to(&url, &serde_json::json!({}), key, true)?;
            invitation_receipt_of(&data, invitation_id, "queued")
        })
    }

    fn revoke_invitation<'a>(
        &'a self,
        person_id: &'a str,
        invitation_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, InvitationReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let person_id = invitation_id_of(person_id)?;
            let invitation_id = invitation_id_of(invitation_id)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let suffix = format!("/invitations/{}/revoke", escape(invitation_id));
            let url = self.people_directory_url(person_id, &suffix);
            let data = self.post_to(&url, &serde_json::json!({}), key, true)?;
            invitation_receipt_of(&data, invitation_id, "revoked")
        })
    }

    fn get_brand_workspace<'a>(&'a self) -> Fut<'a, BrandWorkspace> {
        Box::pin(async move { self.brand_workspace() })
    }

    fn save_brand_draft<'a>(
        &'a self,
        id: Option<&'a str>,
        expected_version: Option<i64>,
        expected_published_version: i64,
        identity: &'a BrandIdentity,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, BrandChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let (want_id, want_version) = match (id, expected_version) {
                (None, None) => (String::new(), 0),
                (Some(id), Some(version)) => (id.to_owned(), version),
                _ => {
                    return Err(AdminError::Invalid(
                        "Use the current positive draft version.".into(),
                    ));
                }
            };
            if !want_id.is_empty() && !text(&want_id, 200) {
                return Err(AdminError::Invalid("draft id is required".into()));
            }
            if want_version < 0 || want_version > BRAND_VERSION_LIMIT {
                return Err(AdminError::Invalid(
                    "Use the current positive draft version.".into(),
                ));
            }
            if !want_id.is_empty() && want_version < 1 {
                return Err(AdminError::Invalid(
                    "Use the current positive draft version.".into(),
                ));
            }
            if !(0..=BRAND_VERSION_LIMIT).contains(&expected_published_version) {
                return Err(AdminError::Invalid(
                    "Review the current published identity version.".into(),
                ));
            }
            let identity = brand_identity_checked(identity)?;
            let reason = brand_reason(reason)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let mut body = serde_json::json!({
                "action": "save",
                "expectedPublishedVersion": expected_published_version,
                "identity": {
                    "identity": {
                        "shortName": identity.short_name,
                        "tagline": identity.tagline,
                    },
                    "visual": {
                        "accentColor": identity.accent_color,
                        "logoPublicationId": identity.logo_publication_id,
                    },
                },
                "reason": reason,
            });
            if !want_id.is_empty() {
                body["id"] = serde_json::json!(want_id);
                body["expectedVersion"] = serde_json::json!(want_version);
            }
            let data = self.post_to(&self.brand_url(""), &body, key, true)?;
            brand_change_of(&data, &want_id, "draft", want_version, None)
        })
    }

    fn publish_brand_draft<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        expected_published_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, BrandChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if !text(id, 200) {
                return Err(AdminError::Invalid("draft id is required".into()));
            }
            if !(1..=BRAND_VERSION_LIMIT).contains(&expected_version) {
                return Err(AdminError::Invalid(
                    "Use the current positive draft version.".into(),
                ));
            }
            if !(0..=BRAND_VERSION_LIMIT).contains(&expected_published_version) {
                return Err(AdminError::Invalid(
                    "Review the current published identity version.".into(),
                ));
            }
            let reason = brand_reason(reason)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "action": "publish",
                "id": id,
                "expectedVersion": expected_version,
                "expectedPublishedVersion": expected_published_version,
                "reason": reason,
            });
            let data = self.post_to(&self.brand_url(""), &body, key, true)?;
            brand_change_of(&data, id, "published", expected_version, Some(expected_published_version))
        })
    }

    fn cancel_brand_draft<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, BrandChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if !text(id, 200) {
                return Err(AdminError::Invalid("draft id is required".into()));
            }
            if !(1..=BRAND_VERSION_LIMIT).contains(&expected_version) {
                return Err(AdminError::Invalid(
                    "Use the current positive draft version.".into(),
                ));
            }
            let reason = brand_reason(reason)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "action": "cancel",
                "id": id,
                "expectedVersion": expected_version,
                "reason": reason,
            });
            let data = self.post_to(&self.brand_url(""), &body, key, true)?;
            brand_change_of(&data, id, "cancelled", expected_version, None)
        })
    }

    fn rollback_brand_version<'a>(
        &'a self,
        published_id: &'a str,
        expected_published_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, BrandRollbackChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if !text(published_id, 200) {
                return Err(AdminError::Invalid("published version id is required".into()));
            }
            if !(1..=BRAND_VERSION_LIMIT).contains(&expected_published_version) {
                return Err(AdminError::Invalid(
                    "Review the current published identity version.".into(),
                ));
            }
            let reason = brand_reason(reason)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "action": "rollback",
                "publishedId": published_id,
                "expectedPublishedVersion": expected_published_version,
                "reason": reason,
            });
            let data = self.post_to(&self.brand_url(""), &body, key, true)?;
            brand_rollback_change_of(&data, published_id, expected_published_version)
        })
    }

    fn change_brand_category_lock<'a>(
        &'a self,
        category: BrandCategory,
        locked: bool,
        expected_version: i64,
        expected_published_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, BrandLockChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if !(0..=BRAND_VERSION_LIMIT).contains(&expected_version) {
                return Err(AdminError::Invalid(
                    "Review the current category lock version.".into(),
                ));
            }
            if !(1..=BRAND_VERSION_LIMIT).contains(&expected_published_version) {
                return Err(AdminError::Invalid(
                    "Review the current published identity version.".into(),
                ));
            }
            let reason = brand_reason(reason)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "action": "category-lock",
                "category": category.as_str(),
                "locked": locked,
                "expectedVersion": expected_version,
                "expectedPublishedVersion": expected_published_version,
                "reason": reason,
            });
            let data = self.post_to(&self.brand_url(""), &body, key, true)?;
            brand_lock_change_of(&data, category, locked, expected_version)
        })
    }

    fn get_billing_workspace<'a>(&'a self) -> Fut<'a, BillingWorkspace> {
        Box::pin(async move { self.billing_workspace() })
    }

    fn get_executive_usage<'a>(&'a self, month: &'a str) -> Fut<'a, ExecutiveUsage> {
        Box::pin(async move { self.executive_usage(month) })
    }

    fn get_feedback_workspace<'a>(&'a self) -> Fut<'a, FeedbackWorkspace> {
        Box::pin(async move { self.feedback_workspace() })
    }

    fn create_feedback<'a>(&'a self, body: &'a str, key: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let checked = feedback_body_of(body)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let payload = serde_json::json!({ "body": checked });
            let data = self.post_to(&self.beta_url("/feedback"), &payload, key, true)?;
            req_text(&data, "id", 200)
                .ok_or_else(|| AdminError::Unavailable("malformed beta feedback response".into()))
        })
    }

    fn get_usage_item<'a>(&'a self, month: &'a str, id: &'a str) -> Fut<'a, Option<UsageItem>> {
        Box::pin(async move {
            self.check_record(id, "record id is required")?;
            let report = self.usage_report(month)?;
            usage_item_in(&report, id)
        })
    }

    fn get_usage_group<'a>(&'a self, month: &'a str, id: &'a str) -> Fut<'a, Option<UsageGroup>> {
        Box::pin(async move {
            self.check_record(id, "record id is required")?;
            let report = self.usage_report(month)?;
            usage_group_in(&report, id)
        })
    }

    fn get_readiness_workspace<'a>(&'a self) -> Fut<'a, ReadinessWorkspace> {
        Box::pin(async move { self.readiness_workspace() })
    }

    fn submit_readiness_release<'a>(
        &'a self,
        draft: &'a ReadinessSubmitDraft,
        key: &'a str,
    ) -> Fut<'a, ReadinessSubmitReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let checked = readiness_submit_checked(draft)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "scopeVersion": checked.scope.version(),
                "softwareVersion": checked.software_version,
                "expectedConfigurationRevision": checked.expected_configuration_revision,
                "expectedSetupVersion": checked.expected_setup_version,
                "reason": checked.reason,
                "evidence": checked.evidence.iter().map(readiness_evidence_value).collect::<Vec<_>>(),
            });
            let data = self.post_to(&self.readiness_url(""), &body, key, true)?;
            readiness_submit_receipt_of(&data)
        })
    }

    fn review_readiness_release<'a>(
        &'a self,
        id: &'a str,
        draft: &'a ReadinessReviewDraft,
        key: &'a str,
    ) -> Fut<'a, ReadinessReviewReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if !text(id, 200) {
                return Err(AdminError::Invalid("release id is required".into()));
            }
            let checked = readiness_review_checked(draft)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "expectedVersion": checked.expected_version,
                "criterionId": checked.criterion_id,
                "state": checked.state.as_str(),
                "reason": checked.reason,
            });
            let url = self.readiness_url(&format!("/{}/review", escape(id)));
            let data = self.post_to(&url, &body, key, true)?;
            readiness_review_receipt_of(&data, id, &checked)
        })
    }

    fn revoke_readiness_release<'a>(
        &'a self,
        id: &'a str,
        draft: &'a ReadinessRevokeDraft,
        key: &'a str,
    ) -> Fut<'a, ReadinessRevokeReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if !text(id, 200) {
                return Err(AdminError::Invalid("release id is required".into()));
            }
            let checked = readiness_revoke_checked(draft)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "expectedVersion": checked.expected_version,
                "reason": checked.reason,
            });
            let url = self.readiness_url(&format!("/{}/revoke", escape(id)));
            let data = self.post_to(&url, &body, key, true)?;
            readiness_revoke_receipt_of(&data, id, &checked)
        })
    }

    fn get_operations_workspace<'a>(&'a self) -> Fut<'a, OperationsWorkspace> {
        Box::pin(async move { self.operations_workspace() })
    }

    fn provision_holding<'a>(
        &'a self,
        draft: &'a ProvisionHoldingDraft,
        key: &'a str,
    ) -> Fut<'a, ProvisionHoldingResult> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let checked = provision_holding_checked(draft)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "holdingId": checked.holding_id,
                "slug": checked.slug,
                "displayName": checked.display_name,
                "writeBinding": checked.write_binding,
                "readBinding": checked.read_binding,
                "filesBinding": checked.files_binding,
                "reason": checked.reason,
            });
            let data =
                self.post_to(&self.platform_url("/operations/provision"), &body, key, true)?;
            provision_holding_result_of(&data, &checked)
        })
    }

    fn recover_dead_letter<'a>(
        &'a self,
        draft: &'a RecoverDeadLetterDraft,
        key: &'a str,
    ) -> Fut<'a, RecoverDeadLetterResult> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let checked = recover_dead_letter_checked(draft)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "holdingId": checked.holding_id,
                "eventId": checked.event_id,
                "expectedAttempts": checked.expected_attempts,
                "expectedLastError": checked.expected_last_error,
                "reason": checked.reason,
            });
            let data =
                self.post_to(&self.platform_url("/operations/recover"), &body, key, true)?;
            recover_dead_letter_result_of(&data, &checked)
        })
    }

    fn run_holding_migration<'a>(
        &'a self,
        draft: &'a RunMigrationDraft,
        key: &'a str,
    ) -> Fut<'a, RunMigrationResult> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            let checked = run_migration_checked(draft)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "holdingId": checked.holding_id,
                "track": MIGRATION_TRACK,
                "reason": checked.reason,
            });
            let data =
                self.post_to(&self.platform_url("/operations/migrate"), &body, key, true)?;
            run_migration_result_of(&data, &checked)
        })
    }

    fn get_commercial_companies<'a>(&'a self) -> Fut<'a, CommercialCompanies> {
        Box::pin(async move { self.commercial_companies() })
    }

    fn get_commercial_packages<'a>(
        &'a self,
        holding_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, CommercialPackagesOverview> {
        Box::pin(async move { self.commercial_packages(holding_id, company_id) })
    }

    fn preview_commercial_packages<'a>(
        &'a self,
        holding_id: &'a str,
        draft: &'a CommercialPackageBatchDraft,
        key: &'a str,
    ) -> Fut<'a, CommercialPackagesPreview> {
        Box::pin(async move {
            self.commercial_checked()?;
            if !text(holding_id, COMMERCIAL_ID_LIMIT) {
                return Err(AdminError::Invalid(
                    "Select one Holding for Company packages.".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let checked = commercial_batch_checked(draft)?;
            let changes: Vec<Value> = checked
                .changes
                .iter()
                .map(|change| {
                    serde_json::json!({
                        "expectedVersion": change.expected_version,
                        "grant": commercial_grant_json(&change.grant),
                    })
                })
                .collect();
            let body = serde_json::json!({
                "holdingId": holding_id,
                "request": {
                    "companyId": checked.company_id,
                    "expectedRevision": checked.expected_revision,
                    "changes": changes,
                    "idempotencyKey": key,
                },
            });
            let data = self.post_to(
                &self.platform_url("/commercial/packages/preview"),
                &body,
                key,
                true,
            )?;
            commercial_packages_preview_of(&data, &checked, key)
        })
    }

    fn record_billing_cost<'a>(
        &'a self,
        draft: &'a BillingCostDraft,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, BillingChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if !(0..=BILLING_VERSION_LIMIT).contains(&expected_version) {
                return Err(AdminError::Invalid(
                    "Review the current billing account version.".into(),
                ));
            }
            let checked = billing_draft_checked(draft)?;
            let reason = billing_reason_checked(reason)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "version": expected_version,
                "reason": reason,
                "periodId": checked.period_id,
                "costId": checked.cost_id,
                "category": checked.category,
                "amountSatang": checked.amount_satang,
                "serviceStart": checked.service_start,
                "serviceEnd": checked.service_end,
                "note": checked.note,
                "simulated": checked.simulated,
                "evidenceId": checked.evidence_id,
                "originalInvoiceId": checked.original_invoice_id,
            });
            let data = self.post_to(&self.billing_url("/costs/record"), &body, key, true)?;
            billing_change_of(&data)
        })
    }

    fn delete_billing_cost<'a>(
        &'a self,
        cost_id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, BillingChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if !text(cost_id, 200) {
                return Err(AdminError::Invalid("billing cost id is required".into()));
            }
            if !(0..=BILLING_VERSION_LIMIT).contains(&expected_version) {
                return Err(AdminError::Invalid(
                    "Review the current billing account version.".into(),
                ));
            }
            let reason = billing_reason_checked(reason)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "version": expected_version,
                "reason": reason,
                "costId": cost_id,
            });
            let data = self.post_to(&self.billing_url("/costs/delete"), &body, key, true)?;
            billing_change_of(&data)
        })
    }

    fn complete_billing_costs<'a>(
        &'a self,
        period_id: &'a str,
        complete: bool,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, BillingChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if !text(period_id, 200) {
                return Err(AdminError::Invalid("billing period id is required".into()));
            }
            if !(0..=BILLING_VERSION_LIMIT).contains(&expected_version) {
                return Err(AdminError::Invalid(
                    "Review the current billing account version.".into(),
                ));
            }
            let reason = billing_reason_checked(reason)?;
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "version": expected_version,
                "reason": reason,
                "periodId": period_id,
                "complete": complete,
            });
            let data = self.post_to(&self.billing_url("/costs/complete"), &body, key, true)?;
            billing_change_of(&data)
        })
    }

    fn get_technology_workspace<'a>(&'a self) -> Fut<'a, TechnologyWorkspace> {
        Box::pin(async move { self.technology_workspace() })
    }

    fn get_directory_work<'a>(&'a self) -> Fut<'a, DirectoryWork> {
        Box::pin(async move { self.directory_work() })
    }

    fn get_admin_entry_choices<'a>(&'a self) -> Fut<'a, Vec<AdminEntryChoice>> {
        Box::pin(async move { self.admin_entry_choices() })
    }

    fn work_role_choices<'a>(&'a self, company_id: &'a str) -> Fut<'a, WorkRoleChoices> {
        Box::pin(async move {
            let reply = self.get_work_roles(company_id)?;
            let data = data_of(&reply.body)?;
            work_role_choices_of(&data, company_id).ok_or_else(|| {
                AdminError::Unavailable("malformed work role choices".into())
            })
        })
    }

    fn select_work_role<'a>(
        &'a self,
        company_id: &'a str,
        assignment_id: &'a str,
        assignment_version: i64,
        revision: i64,
    ) -> Fut<'a, WorkRoleSelected> {
        Box::pin(async move {
            if !work_role_select_ok(company_id, assignment_id, assignment_version, revision) {
                return Err(AdminError::Invalid("invalid work role selection".into()));
            }
            let body = serde_json::json!({
                "assignmentId": assignment_id,
                "assignmentVersion": assignment_version,
                "revision": revision,
            })
            .to_string();
            let reply = self.post_work_role(company_id, &body)?;
            let data = data_of(&reply.body)?;
            work_role_selected_of(&data, company_id, assignment_id).ok_or_else(|| {
                AdminError::Unavailable("malformed work role selection".into())
            })
        })
    }

    fn get_technology_organization<'a>(&'a self) -> Fut<'a, TechnologyOrganizationWorkspace> {
        Box::pin(async move { self.technology_organization() })
    }

    fn preview_provisioning<'a>(
        &'a self,
        draft: &'a ProvisioningDraft,
        key: &'a str,
    ) -> Fut<'a, ProvisioningPreview> {
        Box::pin(async move {
            let body = self.provisioning_body(draft, None, key)?;
            let data = self.post_to(
                &self.technology_url("/provisioning/preview"),
                &body,
                key,
                true,
            )?;
            provisioning_preview_of(&data)
        })
    }

    fn apply_provisioning<'a>(
        &'a self,
        draft: &'a ProvisioningDraft,
        preview_token: &'a str,
        key: &'a str,
    ) -> Fut<'a, ProvisioningChange> {
        Box::pin(async move {
            let body = self.provisioning_body(draft, Some(preview_token), key)?;
            let data =
                self.post_to(&self.technology_url("/provisioning/apply"), &body, key, true)?;
            provisioning_apply_of(&data)
        })
    }

    fn retry_provisioning<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, ProvisioningChange> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AdminError::Invalid("holding slug is required".into()));
            }
            if !text(id, TECH_ID_LIMIT) {
                return Err(AdminError::Invalid(
                    "provisioning operation id is required".into(),
                ));
            }
            if !(1..=TECH_VERSION_LIMIT).contains(&expected_version) {
                return Err(AdminError::Invalid(
                    "provisioning operation version must be positive".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(AdminError::Invalid("valid command key is required".into()));
            }
            let body = serde_json::json!({
                "id": id,
                "expectedVersion": expected_version,
            });
            let data =
                self.post_to(&self.technology_url("/provisioning/retry"), &body, key, true)?;
            provisioning_retry_of(&data, id)
        })
    }

    fn preview_field_sync<'a>(
        &'a self,
        draft: &'a FieldSyncDraft,
        key: &'a str,
    ) -> Fut<'a, FieldSyncPreview> {
        Box::pin(async move {
            let body = self.field_sync_body(draft, None, key)?;
            let data = self.post_to(
                &self.technology_url("/directory/fields/preview"),
                &body,
                key,
                true,
            )?;
            field_sync_preview_of(&data)
        })
    }

    fn sync_fields<'a>(
        &'a self,
        draft: &'a FieldSyncDraft,
        preview_token: &'a str,
        key: &'a str,
    ) -> Fut<'a, FieldSyncReceipt> {
        Box::pin(async move {
            let body = self.field_sync_body(draft, Some(preview_token), key)?;
            let data = self.post_to(
                &self.technology_url("/directory/fields/sync"),
                &body,
                key,
                true,
            )?;
            field_sync_receipt_of(&data, draft)
        })
    }
}

fn access_of_body(body: &str) -> Option<Access> {
    let root: Value = serde_json::from_str(body).ok()?;
    let context = root.get("context")?;
    let permissions = context.get("permissions")?.as_array()?;
    let has = |name: &str| permissions.iter().any(|item| item.as_str() == Some(name));
    let modules = context
        .get("modules")
        .and_then(Value::as_array)
        .filter(|items| items.len() <= 512)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str())
                .filter(|value| text(value, 200) && !value.is_empty())
                .map(str::to_owned)
                .collect::<Vec<String>>()
        })
        .unwrap_or_default();
    let scope_kind = req_text(context, "assignmentScopeKind", 200)
        .filter(|value| !value.is_empty())
        .filter(|value| matches!(value.as_str(), "holding" | "branch" | "department"));
    let deployment_edition = req_text(context, "edition", 200)
        .filter(|value| matches!(value.as_str(), "community" | "enterprise"));
    Some(Access {
        ai_read: has("records.read"),
        iam_read: has("iam.read"),
        ai_manage: has("ai.manage"),
        iam_manage: has("iam.manage"),
        directory_apply: has("iam.directory.apply"),
        directory_manage: has("iam.directory.manage"),
        iam_roles_manage: has("iam.roles.manage"),
        iam_review: has("iam.review"),
        iam_self: has("iam.self"),
        manage_erpx_access: has("manage_erpx.access"),
        automation_cross_company_manage: has(AUTOMATION_CROSS_COMPANY_MANAGE),
        modules,
        scope_kind,
        deployment_edition,
        role: req_text(context, "role", 200).filter(|value| !value.is_empty()),
    })
}

fn billing_context(root: &Value) -> Option<(bool, String)> {
    let context = root.get("context")?;
    let platform = context.get("platform")?.as_bool()?;
    let role = req_text(context, "role", 200).filter(|value| !value.is_empty())?;
    let holding_id = req_text(context, "holdingId", 200)?;
    Some((platform && role == "platform_admin", holding_id))
}

fn readiness_context_flags(root: &Value) -> Option<(bool, Vec<String>, Option<String>)> {
    let context = root.get("context")?;
    let raw = context.get("permissions")?.as_array()?;
    if raw.len() > 512 {
        return None;
    }
    let mut permissions = Vec::with_capacity(raw.len());
    for item in raw {
        let value = item.as_str()?;
        if !text(value, 200) {
            return None;
        }
        permissions.push(value.to_owned());
    }
    let current_user_id = match context.get("userId") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_text(context, "userId", 200)?),
    };
    let can_submit = permissions.iter().any(|value| value == "organization.manage");
    Some((can_submit, permissions, current_user_id))
}

fn readiness_int(row: &Value, key: &str) -> Option<i64> {
    let value = row.get(key)?;
    value.is_i64().then(|| value.as_i64()).flatten()
}

fn readiness_opt_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key)? {
        Value::Null => Some(None),
        value if value.is_i64() => value.as_i64().map(Some),
        _ => None,
    }
}

fn readiness_sha_ok(value: &str) -> bool {
    value.chars().count() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn readiness_reason_checked(value: &str) -> Result<String, AdminError> {
    let reason = value.trim();
    if !(3..=READINESS_REASON_LIMIT).contains(&reason.chars().count()) {
        return Err(AdminError::Invalid(
            "Provide a readiness reason of at least 3 characters.".into(),
        ));
    }
    Ok(reason.to_owned())
}

fn readiness_evidence_checked(
    entry: &ReadinessEvidenceEntry,
    scope: ReadinessScope,
) -> Result<ReadinessEvidenceEntry, AdminError> {
    if !scope
        .criteria()
        .iter()
        .any(|(candidate, _)| *candidate == entry.criterion_id)
    {
        return Err(AdminError::Invalid(
            "evidence criterion is outside the release scope".into(),
        ));
    }
    let summary = readiness_reason_checked(&entry.summary)?;
    if entry.files.is_empty() || entry.files.len() > READINESS_FILES_LIMIT {
        return Err(AdminError::Invalid(
            "evidence needs between 1 and 30 files per criterion".into(),
        ));
    }
    let mut files = Vec::with_capacity(entry.files.len());
    for file in &entry.files {
        let reference = file.reference.trim();
        if reference.is_empty() || reference.chars().count() > 1_000 || !text(reference, 1_000)
        {
            return Err(AdminError::Invalid("evidence file reference is invalid".into()));
        }
        if !readiness_sha_ok(&file.sha256) {
            return Err(AdminError::Invalid(
                "evidence file sha256 must be 64 lowercase hex characters".into(),
            ));
        }
        files.push(ReadinessEvidenceFile {
            reference: reference.to_owned(),
            sha256: file.sha256.clone(),
        });
    }
    Ok(ReadinessEvidenceEntry {
        criterion_id: entry.criterion_id.clone(),
        summary,
        files,
    })
}

fn readiness_submit_checked(
    draft: &ReadinessSubmitDraft,
) -> Result<ReadinessSubmitDraft, AdminError> {
    let software_version = draft.software_version.trim();
    if software_version.is_empty() || software_version.chars().count() > 100 {
        return Err(AdminError::Invalid(
            "software version is required".into(),
        ));
    }
    if !(0..=READINESS_VERSION_LIMIT).contains(&draft.expected_configuration_revision)
        || !(1..=READINESS_VERSION_LIMIT).contains(&draft.expected_setup_version)
    {
        return Err(AdminError::Invalid(
            "review the current configuration and setup versions".into(),
        ));
    }
    let reason = readiness_reason_checked(&draft.reason)?;
    let criteria = draft.scope.criteria();
    if draft.evidence.len() != criteria.len() {
        return Err(AdminError::Invalid(
            "evidence is required for every release criterion".into(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    let mut evidence = Vec::with_capacity(draft.evidence.len());
    for entry in &draft.evidence {
        let checked = readiness_evidence_checked(entry, draft.scope)?;
        if !seen.insert(checked.criterion_id.clone()) {
            return Err(AdminError::Invalid(
                "evidence criterion is duplicated".into(),
            ));
        }
        evidence.push(checked);
    }
    Ok(ReadinessSubmitDraft {
        scope: draft.scope,
        software_version: software_version.to_owned(),
        expected_configuration_revision: draft.expected_configuration_revision,
        expected_setup_version: draft.expected_setup_version,
        reason,
        evidence,
    })
}

fn readiness_review_checked(
    draft: &ReadinessReviewDraft,
) -> Result<ReadinessReviewDraft, AdminError> {
    if !(1..=READINESS_VERSION_LIMIT).contains(&draft.expected_version) {
        return Err(AdminError::Invalid(
            "review the current release version".into(),
        ));
    }
    if readiness_criterion_permission(&draft.criterion_id).is_none() {
        return Err(AdminError::Invalid("unknown release criterion".into()));
    }
    Ok(ReadinessReviewDraft {
        expected_version: draft.expected_version,
        criterion_id: draft.criterion_id.clone(),
        state: draft.state,
        reason: readiness_reason_checked(&draft.reason)?,
    })
}

fn readiness_revoke_checked(
    draft: &ReadinessRevokeDraft,
) -> Result<ReadinessRevokeDraft, AdminError> {
    if !(1..=READINESS_VERSION_LIMIT).contains(&draft.expected_version) {
        return Err(AdminError::Invalid(
            "review the current release version".into(),
        ));
    }
    Ok(ReadinessRevokeDraft {
        expected_version: draft.expected_version,
        reason: readiness_reason_checked(&draft.reason)?,
    })
}

fn readiness_evidence_value(entry: &ReadinessEvidenceEntry) -> Value {
    serde_json::json!({
        "criterionId": entry.criterion_id,
        "summary": entry.summary,
        "files": entry.files.iter().map(|file| serde_json::json!({
            "reference": file.reference,
            "sha256": file.sha256,
        })).collect::<Vec<_>>(),
    })
}

fn readiness_submit_receipt_of(data: &Value) -> Result<ReadinessSubmitReceipt, AdminError> {
    let malformed = || AdminError::Unavailable("malformed release submission receipt".into());
    let id = req_text(data, "id", 200).ok_or_else(malformed)?;
    let version = readiness_int(data, "version").ok_or_else(malformed)?;
    let state = req_text(data, "state", 32).ok_or_else(malformed)?;
    if version != 1 || state != "pending" {
        return Err(AdminError::Unavailable(
            "release submission receipt mismatch".into(),
        ));
    }
    Ok(ReadinessSubmitReceipt { id, version, state })
}

fn readiness_review_receipt_of(
    data: &Value,
    id: &str,
    draft: &ReadinessReviewDraft,
) -> Result<ReadinessReviewReceipt, AdminError> {
    let malformed = || AdminError::Unavailable("malformed release review receipt".into());
    let got_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    let version = readiness_int(data, "version").ok_or_else(malformed)?;
    let criterion_id = req_text(data, "criterionId", 200).ok_or_else(malformed)?;
    let state = req_text(data, "state", 32).ok_or_else(malformed)?;
    if got_id != id
        || version != draft.expected_version + 1
        || criterion_id != draft.criterion_id
        || state != draft.state.as_str()
    {
        return Err(AdminError::Unavailable("release review receipt mismatch".into()));
    }
    Ok(ReadinessReviewReceipt {
        id: got_id,
        version,
        criterion_id,
        state,
    })
}

fn readiness_revoke_receipt_of(
    data: &Value,
    id: &str,
    draft: &ReadinessRevokeDraft,
) -> Result<ReadinessRevokeReceipt, AdminError> {
    let malformed = || AdminError::Unavailable("malformed release revocation receipt".into());
    let got_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    let version = readiness_int(data, "version").ok_or_else(malformed)?;
    let state = req_text(data, "state", 32).ok_or_else(malformed)?;
    if got_id != id || version != draft.expected_version + 1 || state != "pending" {
        return Err(AdminError::Unavailable(
            "release revocation receipt mismatch".into(),
        ));
    }
    Ok(ReadinessRevokeReceipt {
        id: got_id,
        version,
        state,
    })
}

fn readiness_inputs_of(row: &Value) -> Option<ReadinessInputs> {
    let scope_version = req_text(row, "scopeVersion", 100)?;
    ReadinessScope::parse(&scope_version)?;
    let software_version = req_text(row, "softwareVersion", 100)?;
    let configuration_revision = readiness_int(row, "configurationRevision")?;
    let setup_version = readiness_int(row, "setupVersion")?;
    if !(0..=READINESS_VERSION_LIMIT).contains(&configuration_revision)
        || !(0..=READINESS_VERSION_LIMIT).contains(&setup_version)
    {
        return None;
    }
    Some(ReadinessInputs {
        scope_version,
        software_version,
        configuration_revision,
        setup_version,
        setup_accepted: row.get("setupAccepted")?.as_bool()?,
        establishment_count: readiness_int(row, "establishmentCount")?,
        currency_compatible: row.get("currencyCompatible")?.as_bool()?,
    })
}

fn readiness_gate_of(row: &Value) -> Option<ReadinessGate> {
    let id = req_text(row, "id", 200)?;
    let label = row.get("label")?.as_str()?;
    if label.trim().is_empty() || !message_text(label) {
        return None;
    }
    let owner = row.get("owner")?.as_str()?;
    if owner.trim().is_empty() || !message_text(owner) {
        return None;
    }
    let permission = req_text(row, "permission", 200)?;
    let state = req_text(row, "state", 32)?;
    if ReadinessReviewState::parse(&state).is_none() {
        return None;
    }
    Some(ReadinessGate {
        id,
        label: label.to_owned(),
        owner: owner.to_owned(),
        permission,
        state,
        reviewer_id: opt_text(row, "reviewerId", 200)?,
        reason: opt_message(row, "reason")?,
        reviewed_at: readiness_opt_int(row, "reviewedAt")?,
    })
}

fn readiness_evidence_file_of(row: &Value) -> Option<ReadinessEvidenceFile> {
    let reference = row.get("reference")?.as_str()?;
    if reference.is_empty() || reference.chars().count() > 1_000 || !text(reference, 1_000) {
        return None;
    }
    let sha256 = req_text(row, "sha256", 64)?;
    if !readiness_sha_ok(&sha256) {
        return None;
    }
    Some(ReadinessEvidenceFile {
        reference: reference.to_owned(),
        sha256,
    })
}

fn readiness_evidence_entry_of(
    row: &Value,
    scope: ReadinessScope,
) -> Option<ReadinessEvidenceEntry> {
    let criterion_id = req_text(row, "criterionId", 200)?;
    if !scope
        .criteria()
        .iter()
        .any(|(candidate, _)| *candidate == criterion_id)
    {
        return None;
    }
    let summary = row.get("summary")?.as_str()?;
    if !(3..=READINESS_REASON_LIMIT).contains(&summary.trim().chars().count())
        || !message_text(summary)
    {
        return None;
    }
    let raw_files = row.get("files")?.as_array()?;
    if raw_files.is_empty() || raw_files.len() > READINESS_FILES_LIMIT {
        return None;
    }
    let mut files = Vec::with_capacity(raw_files.len());
    for file in raw_files {
        files.push(readiness_evidence_file_of(file)?);
    }
    Some(ReadinessEvidenceEntry {
        criterion_id,
        summary: summary.trim().to_owned(),
        files,
    })
}

fn readiness_release_of(row: &Value, scope: ReadinessScope) -> Option<ReadinessRelease> {
    let id = req_text(row, "id", 200)?;
    let version = readiness_int(row, "version")?;
    if !(1..=READINESS_VERSION_LIMIT).contains(&version) {
        return None;
    }
    let requested_by = req_text(row, "requestedBy", 200)?;
    let reason = row.get("reason")?.as_str()?;
    if reason.trim().is_empty() || !message_text(reason) {
        return None;
    }
    let scope_version = req_text(row, "scopeVersion", 100)?;
    if ReadinessScope::parse(&scope_version)? != scope {
        return None;
    }
    let software_version = req_text(row, "softwareVersion", 100)?;
    let configuration_revision = readiness_int(row, "configurationRevision")?;
    let setup_version = readiness_int(row, "setupVersion")?;
    if !(0..=READINESS_VERSION_LIMIT).contains(&configuration_revision)
        || !(1..=READINESS_VERSION_LIMIT).contains(&setup_version)
    {
        return None;
    }
    let evidence_sha256 = req_text(row, "evidenceSha256", 64)?;
    if !readiness_sha_ok(&evidence_sha256) {
        return None;
    }
    let raw_evidence = row.get("evidence")?.as_array()?;
    if raw_evidence.len() != scope.criteria().len() {
        return None;
    }
    let mut evidence = Vec::with_capacity(raw_evidence.len());
    let mut seen = std::collections::HashSet::new();
    for entry in raw_evidence {
        let parsed = readiness_evidence_entry_of(entry, scope)?;
        if !seen.insert(parsed.criterion_id.clone()) {
            return None;
        }
        evidence.push(parsed);
    }
    Some(ReadinessRelease {
        id,
        version,
        requested_by,
        reason: reason.to_owned(),
        scope_version,
        software_version,
        configuration_revision,
        setup_version,
        evidence_sha256,
        evidence,
        revoked_at: readiness_opt_int(row, "revokedAt")?,
        created_at: readiness_int(row, "createdAt")?,
    })
}

fn readiness_workspace_of(
    data: &Value,
    can_submit: bool,
    permissions: Vec<String>,
    current_user_id: Option<String>,
) -> Result<ReadinessWorkspace, AdminError> {
    let malformed = || AdminError::Unavailable("malformed business readiness workspace".into());
    let state = req_text(data, "state", 32).ok_or_else(malformed)?;
    if ReadinessReviewState::parse(&state).is_none() {
        return Err(malformed());
    }
    let inputs = readiness_inputs_of(data.get("inputs").ok_or_else(malformed)?)
        .ok_or_else(malformed)?;
    if !(0..=READINESS_VERSION_LIMIT).contains(&inputs.establishment_count) {
        return Err(malformed());
    }
    let scope = ReadinessScope::parse(&inputs.scope_version).ok_or_else(malformed)?;
    let release = match data.get("release").ok_or_else(malformed)? {
        Value::Null => None,
        row => Some(
            readiness_release_of(row, scope)
                .ok_or_else(|| AdminError::Unavailable("malformed readiness release row".into()))?,
        ),
    };
    let raw_gates = data
        .get("gates")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_gates.len() != scope.criteria().len() {
        return Err(malformed());
    }
    let mut gates = Vec::with_capacity(raw_gates.len());
    let mut seen = std::collections::HashSet::new();
    for row in raw_gates {
        let gate = readiness_gate_of(row)
            .ok_or_else(|| AdminError::Unavailable("malformed readiness gate row".into()))?;
        let expected = scope
            .criteria()
            .iter()
            .find(|(candidate, _)| *candidate == gate.id)
            .ok_or_else(malformed)?;
        if expected.1 != gate.permission || !seen.insert(gate.id.clone()) {
            return Err(malformed());
        }
        gates.push(gate);
    }
    let raw_blockers = data
        .get("blockers")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_blockers.len() > READINESS_BLOCKER_LIMIT {
        return Err(malformed());
    }
    let mut blockers = Vec::with_capacity(raw_blockers.len());
    for item in raw_blockers {
        let text_value = item.as_str().ok_or_else(malformed)?;
        if text_value.trim().is_empty() || !message_text(text_value) {
            return Err(malformed());
        }
        blockers.push(text_value.to_owned());
    }
    Ok(ReadinessWorkspace {
        state,
        inputs,
        release,
        gates,
        blockers,
        can_submit,
        permissions,
        current_user_id,
    })
}

fn session_change_of(
    data: &Value,
    id: &str,
    action: SessionAction,
    expected_version: i64,
) -> Result<SessionChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed session change row".into());
    let got_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    if got_id != id {
        return Err(AdminError::Unavailable("session change id mismatch".into()));
    }
    let got_action = req_text(data, "action", 32)
        .and_then(|value| SessionAction::parse(&value))
        .ok_or_else(malformed)?;
    if got_action != action {
        return Err(AdminError::Unavailable(
            "session change action mismatch".into(),
        ));
    }
    let version = req_int(data, "version", 1).ok_or_else(malformed)?;
    if version != expected_version.saturating_add(1) {
        return Err(AdminError::Unavailable(
            "session change version mismatch".into(),
        ));
    }
    Ok(SessionChange {
        id: got_id,
        version,
        action: got_action,
    })
}

fn data_of(body: &str) -> Result<Value, AdminError> {
    data_envelope(body).map_err(AdminError::Unavailable)
}

fn text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && !value
            .chars()
            .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}'))
}

fn message_text(value: &str) -> bool {
    value.chars().count() <= 2000
        && !value.chars().any(|c| {
            matches!(
                c,
                '\u{0000}'..='\u{0008}' | '\u{000b}' | '\u{000c}' | '\u{000e}'..='\u{001f}'
                    | '\u{007f}'
            )
        })
}

fn req_text(row: &Value, key: &str, max: usize) -> Option<String> {
    let value = row.get(key)?.as_str()?;
    text(value, max).then(|| value.to_owned())
}

fn opt_text(row: &Value, key: &str, max: usize) -> Option<Option<String>> {
    match row.get(key)? {
        Value::Null => Some(None),
        Value::String(value) if text(value, max) => Some(Some(value.clone())),
        _ => None,
    }
}

fn opt_message(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key)? {
        Value::Null => Some(None),
        Value::String(value) if message_text(value) => Some(Some(value.clone())),
        _ => None,
    }
}

fn req_int(row: &Value, key: &str, min: i64) -> Option<i64> {
    row.get(key)?.as_i64().filter(|value| *value >= min)
}

fn opt_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key)? {
        Value::Null => Some(None),
        Value::Number(value) => value.as_i64().filter(|n| *n >= 0).map(Some),
        _ => None,
    }
}

fn digest(row: &Value, key: &str) -> Option<String> {
    let value = row.get(key)?.as_str()?;
    (value.chars().count() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
    .then(|| value.to_owned())
}

fn invocation_of(row: &Value) -> Option<Invocation> {
    let outcome = req_text(row, "outcome", 16)?;
    if !matches!(outcome.as_str(), "succeeded" | "failed") {
        return None;
    }
    Some(Invocation {
        id: req_text(row, "id", 200)?,
        session_id: req_text(row, "session_id", 200)?,
        turn_id: req_text(row, "turn_id", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        user_id: req_text(row, "user_id", 200)?,
        agent_version_id: opt_text(row, "agent_version_id", 200)?,
        question_digest: digest(row, "question_digest")?,
        sources_digest: digest(row, "sources_digest")?,
        outcome,
        input_tokens: opt_int(row, "input_tokens")?,
        output_tokens: opt_int(row, "output_tokens")?,
        error: opt_message(row, "error")?,
        created_at: req_int(row, "created_at", 0)?,
    })
}

fn session_of(row: &Value) -> Option<Session> {
    let status = req_text(row, "status", 16)?;
    if !matches!(status.as_str(), "active" | "expired") {
        return None;
    }
    let effective_status = req_text(row, "effective_status", 16)?;
    if !matches!(effective_status.as_str(), "active" | "expired") {
        return None;
    }
    if status == "expired" && effective_status != "expired" {
        return None;
    }
    if effective_status == "active" && status != "active" {
        return None;
    }
    let legal_hold = row.get("legal_hold")?.as_bool()?;
    let hold_reason = opt_message(row, "hold_reason")?;
    if legal_hold != hold_reason.is_some() {
        return None;
    }
    Some(Session {
        id: req_text(row, "id", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        user_id: req_text(row, "user_id", 200)?,
        assignment_id: req_text(row, "assignment_id", 200)?,
        conversation_key: req_text(row, "conversation_key", 400)?,
        generation: req_int(row, "generation", 1)?,
        created_at: req_int(row, "created_at", 0)?,
        status,
        expires_at: req_int(row, "expires_at", 0)?,
        legal_hold,
        hold_reason,
        version: req_int(row, "version", 1)?,
        last_used_at: req_int(row, "last_used_at", 0)?,
        updated_at: req_int(row, "updated_at", 0)?,
        effective_status,
    })
}

fn company_check<'a>(
    expected: Option<&str>,
    companies: impl Iterator<Item = &'a str>,
    message: &str,
) -> Result<(), AdminError> {
    let mut seen: Option<&str> = None;
    for company in companies {
        if let Some(want) = expected {
            if company != want {
                return Err(AdminError::Unavailable(message.into()));
            }
        }
        match seen {
            None => seen = Some(company),
            Some(prev) if prev != company => {
                return Err(AdminError::Unavailable(message.into()));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

fn workspace_of(data: &Value, expected: Option<&str>) -> Result<EvidenceWorkspace, AdminError> {
    let malformed = || AdminError::Unavailable("malformed agent evidence workspace".into());
    let now = data
        .get("now")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1)
        .ok_or_else(malformed)?;
    let raw_invocations = data
        .get("invocations")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_sessions = data
        .get("sessions")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_invocations.len() > INVOCATION_LIMIT || raw_sessions.len() > SESSION_LIMIT {
        return Err(malformed());
    }
    let mut invocations = Vec::with_capacity(raw_invocations.len());
    for row in raw_invocations {
        let parsed = invocation_of(row).ok_or_else(|| {
            AdminError::Unavailable("malformed invocation row".into())
        })?;
        invocations.push(parsed);
    }
    let mut sessions = Vec::with_capacity(raw_sessions.len());
    for row in raw_sessions {
        let parsed =
            session_of(row).ok_or_else(|| AdminError::Unavailable("malformed session row".into()))?;
        sessions.push(parsed);
    }
    let mut seen = std::collections::HashSet::new();
    if !invocations
        .iter()
        .all(|row| seen.insert(row.id.as_str()))
    {
        return Err(malformed());
    }
    seen.clear();
    if !sessions.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    company_check(
        expected,
        invocations
            .iter()
            .map(|row| row.company_id.as_str())
            .chain(sessions.iter().map(|row| row.company_id.as_str())),
        "company mismatch in agent evidence workspace",
    )?;
    Ok(EvidenceWorkspace {
        now,
        invocations,
        sessions,
    })
}

fn pool_of(row: &Value) -> Option<Pool> {
    let status = req_text(row, "status", 16)?;
    if !matches!(status.as_str(), "active" | "retired") {
        return None;
    }
    Some(Pool {
        id: req_text(row, "id", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        name: req_text(row, "name", 200)?,
        status,
        created_by: req_text(row, "created_by", 200)?,
        version: req_int(row, "version", 1)?,
        created_at: req_int(row, "created_at", 0)?,
        updated_at: req_int(row, "updated_at", 0)?,
    })
}

fn assignment_of(row: &Value) -> Option<Assignment> {
    let status = req_text(row, "status", 16)?;
    if !matches!(status.as_str(), "active" | "revoked") {
        return None;
    }
    let pool_id = opt_text(row, "pool_id", 200)?;
    let user_id = opt_text(row, "user_id", 200)?;
    if pool_id.is_some() == user_id.is_some() {
        return None;
    }
    let revoked_by = opt_text(row, "revoked_by", 200)?;
    if (status == "revoked") != revoked_by.is_some() {
        return None;
    }
    Some(Assignment {
        id: req_text(row, "id", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        agent_version_id: req_text(row, "agent_version_id", 200)?,
        version_number: req_int(row, "version_number", 1)?,
        agent_name: req_text(row, "agent_name", 200)?,
        pool_id,
        user_id,
        scope_path: req_text(row, "scope_path", 300)?,
        status,
        created_by: req_text(row, "created_by", 200)?,
        revoked_by,
        version: req_int(row, "version", 1)?,
        created_at: req_int(row, "created_at", 0)?,
        updated_at: req_int(row, "updated_at", 0)?,
    })
}

fn version_of(row: &Value) -> Option<AgentVersion> {
    let status = req_text(row, "status", 16)?;
    if !matches!(
        status.as_str(),
        "draft" | "approved" | "rejected" | "retired"
    ) {
        return None;
    }
    Some(AgentVersion {
        id: req_text(row, "id", 200)?,
        agent_id: req_text(row, "agent_id", 200)?,
        agent_name: req_text(row, "agent_name", 200)?,
        version_number: req_int(row, "version_number", 1)?,
        status,
        created_by: req_text(row, "created_by", 200)?,
        reviewed_by: opt_text(row, "reviewed_by", 200)?,
        version: req_int(row, "version", 1)?,
        created_at: req_int(row, "created_at", 0)?,
        updated_at: req_int(row, "updated_at", 0)?,
    })
}

fn agent_of(row: &Value) -> Option<Agent> {
    let status = req_text(row, "status", 16)?;
    if !matches!(
        status.as_str(),
        "draft" | "approved" | "rejected" | "retired"
    ) {
        return None;
    }
    Some(Agent {
        id: req_text(row, "id", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        name: req_text(row, "name", 200)?,
        purpose: req_text(row, "purpose", 3000)?,
        status,
        created_by: req_text(row, "created_by", 200)?,
        reviewed_by: opt_text(row, "reviewed_by", 200)?,
        version: req_int(row, "version", 1)?,
        created_at: req_int(row, "created_at", 0)?,
        updated_at: req_int(row, "updated_at", 0)?,
    })
}

fn governance_of(
    data: &Value,
    expected: Option<&str>,
) -> Result<GovernanceWorkspace, AdminError> {
    let malformed = || AdminError::Unavailable("malformed agent governance workspace".into());
    let raw_agents = data
        .get("agents")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_pools = data.get("pools").and_then(Value::as_array).ok_or_else(malformed)?;
    let raw_assignments = data
        .get("assignments")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_versions = data
        .get("versions")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_agents.len() > GOVERNANCE_LIMIT
        || raw_pools.len() > GOVERNANCE_LIMIT
        || raw_assignments.len() > GOVERNANCE_LIMIT
        || raw_versions.len() > GOVERNANCE_LIMIT
    {
        return Err(malformed());
    }
    let mut agents = Vec::with_capacity(raw_agents.len());
    for row in raw_agents {
        agents.push(
            agent_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed agent row".into()))?,
        );
    }
    let mut pools = Vec::with_capacity(raw_pools.len());
    for row in raw_pools {
        pools.push(
            pool_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed pool row".into()))?,
        );
    }
    let mut assignments = Vec::with_capacity(raw_assignments.len());
    for row in raw_assignments {
        assignments.push(
            assignment_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed assignment row".into()))?,
        );
    }
    let mut versions = Vec::with_capacity(raw_versions.len());
    for row in raw_versions {
        versions.push(
            version_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed version row".into()))?,
        );
    }
    let mut seen = std::collections::HashSet::new();
    if !pools.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !assignments.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !versions.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !agents.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    company_check(
        expected,
        agents
            .iter()
            .map(|row| row.company_id.as_str())
            .chain(pools.iter().map(|row| row.company_id.as_str()))
            .chain(assignments.iter().map(|row| row.company_id.as_str())),
        "company mismatch in agent governance workspace",
    )?;
    Ok(GovernanceWorkspace {
        agents,
        pools,
        assignments,
        versions,
    })
}

fn pool_change_of(
    data: &Value,
    id: &str,
    action: PoolAction,
    expected_version: i64,
) -> Result<PoolChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed pool change row".into());
    let got_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    if got_id != id {
        return Err(AdminError::Unavailable("pool change id mismatch".into()));
    }
    let status = req_text(data, "status", 16).ok_or_else(malformed)?;
    let want = match action {
        PoolAction::Retire => "retired",
        PoolAction::ReplaceMembers => "active",
    };
    if status != want {
        return Err(AdminError::Unavailable(
            "pool change status mismatch".into(),
        ));
    }
    let version = req_int(data, "version", 1).ok_or_else(malformed)?;
    if version != expected_version.saturating_add(1) {
        return Err(AdminError::Unavailable(
            "pool change version mismatch".into(),
        ));
    }
    Ok(PoolChange {
        id: got_id,
        status,
        version,
    })
}

fn pool_create_of(data: &Value) -> Result<PoolChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed pool change row".into());
    let id = req_text(data, "id", 200).ok_or_else(malformed)?;
    let status = req_text(data, "status", 16).ok_or_else(malformed)?;
    if status != "active" {
        return Err(AdminError::Unavailable(
            "pool change status mismatch".into(),
        ));
    }
    let version = req_int(data, "version", 1).ok_or_else(malformed)?;
    if version != 1 {
        return Err(AdminError::Unavailable(
            "pool change version mismatch".into(),
        ));
    }
    Ok(PoolChange { id, status, version })
}

fn assignment_change_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<AssignmentChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed assignment change row".into());
    let got_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    if got_id != id {
        return Err(AdminError::Unavailable("assignment change id mismatch".into()));
    }
    let status = req_text(data, "status", 16).ok_or_else(malformed)?;
    if status != "revoked" {
        return Err(AdminError::Unavailable(
            "assignment change status mismatch".into(),
        ));
    }
    let version = req_int(data, "version", 1).ok_or_else(malformed)?;
    if version != expected_version.saturating_add(1) {
        return Err(AdminError::Unavailable(
            "assignment change version mismatch".into(),
        ));
    }
    Ok(AssignmentChange {
        id: got_id,
        status,
        version,
    })
}

fn version_change_of(
    data: &Value,
    id: &str,
    action: VersionAction,
    expected_version: i64,
) -> Result<VersionChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed version change row".into());
    let got_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    if got_id != id {
        return Err(AdminError::Unavailable("version change id mismatch".into()));
    }
    let status = req_text(data, "status", 16).ok_or_else(malformed)?;
    if status != action.status() {
        return Err(AdminError::Unavailable(
            "version change status mismatch".into(),
        ));
    }
    let version = req_int(data, "version", 1).ok_or_else(malformed)?;
    if version != expected_version.saturating_add(1) {
        return Err(AdminError::Unavailable(
            "version change version mismatch".into(),
        ));
    }
    Ok(VersionChange {
        id: got_id,
        status,
        version,
    })
}

fn agent_change_of(
    data: &Value,
    id: &str,
    want_status: &str,
    want_version: i64,
) -> Result<AgentChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed agent change row".into());
    let got_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    if !id.is_empty() && got_id != id {
        return Err(AdminError::Unavailable("agent change id mismatch".into()));
    }
    let status = req_text(data, "status", 16).ok_or_else(malformed)?;
    if status != want_status {
        return Err(AdminError::Unavailable(
            "agent change status mismatch".into(),
        ));
    }
    let version = req_int(data, "version", 1).ok_or_else(malformed)?;
    if version != want_version {
        return Err(AdminError::Unavailable(
            "agent change version mismatch".into(),
        ));
    }
    Ok(AgentChange {
        id: got_id,
        status,
        version,
    })
}

fn iam_assignment_of(row: &Value) -> Option<IamAssignment> {
    let scope_kind = req_text(row, "scope_kind", 16)?;
    if !matches!(scope_kind.as_str(), "holding" | "branch" | "department") {
        return None;
    }
    let source = req_text(row, "source", 32)?;
    if !matches!(
        source.as_str(),
        "legacy"
            | "manual"
            | "directory"
            | "emergency"
            | "policy"
            | "lifecycle"
            | "provisioning"
    ) {
        return None;
    }
    let modules = row.get("modules_json")?.as_str()?;
    if modules.chars().count() > 100_000 || serde_json::from_str::<Value>(modules).is_err() {
        return None;
    }
    if let Some(value) = opt_text(row, "identity_status", 16)? {
        if !matches!(value.as_str(), "active" | "suspended" | "superseded") {
            return None;
        }
    }
    if let Some(value) = opt_text(row, "login_policy", 16)? {
        if !matches!(value.as_str(), "local" | "directory" | "emergency") {
            return None;
        }
    }
    opt_text(row, "parent_id", 200)?;
    opt_text(row, "source_id", 200)?;
    opt_text(row, "person_id", 200)?;
    opt_text(row, "connection_id", 200)?;
    opt_text(row, "mapping_connection_id", 200)?;
    opt_text(row, "group_name", 300)?;
    opt_int(row, "identity_version")?;
    opt_int(row, "observed_at")?;
    match row.get("directory_enabled")? {
        Value::Null | Value::Bool(_) => {}
        _ => return None,
    }
    let valid_from = req_int(row, "valid_from", 0)?;
    let valid_until = req_int(row, "valid_until", 0)?;
    if valid_until <= valid_from {
        return None;
    }
    let revoked_at = opt_int(row, "revoked_at")?;
    if revoked_at.is_some_and(|revoked| revoked < valid_from) {
        return None;
    }
    let version = req_int(row, "version", 1)?;
    if version > IAM_VERSION_LIMIT {
        return None;
    }
    let active = row.get("active")?.as_bool()?;
    if active && revoked_at.is_some() {
        return None;
    }
    Some(IamAssignment {
        id: req_text(row, "id", 200)?,
        user_id: req_text(row, "user_id", 200)?,
        role: req_text(row, "role", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        branch_id: opt_text(row, "branch_id", 200)?,
        valid_from,
        valid_until,
        revoked_at,
        version,
        scope_kind,
        scope_node_id: opt_text(row, "scope_node_id", 200)?,
        source,
        active,
    })
}

fn iam_role_of(row: &Value) -> Option<(IamRole, String)> {
    let status = req_text(row, "status", 16)?;
    if !matches!(status.as_str(), "active" | "archived") {
        return None;
    }
    let company_id = req_text(row, "companyId", 200)?;
    row.get("builtIn")?.as_bool()?;
    for key in ["permissions", "grantablePermissions", "scopes"] {
        let values = row.get(key)?.as_array()?;
        if values.len() > 1000 {
            return None;
        }
        for value in values {
            if !text(value.as_str()?, 200) {
                return None;
            }
        }
    }
    Some((
        IamRole {
            id: req_text(row, "id", 200)?,
            name: req_text(row, "name", 300)?,
            status,
            revision: req_int(row, "revision", 1)?,
        },
        company_id,
    ))
}

fn iam_workspace_of(
    data: &Value,
    expected: Option<&str>,
    expected_assignment: Option<&str>,
    expected_user: Option<&str>,
) -> Result<IamWorkspace, AdminError> {
    let malformed = || AdminError::Unavailable("malformed iam assignment workspace".into());
    let evaluated_at = data
        .get("evaluatedAt")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 0)
        .ok_or_else(malformed)?;
    let scope_kind = req_text(data, "scopeKind", 16).ok_or_else(malformed)?;
    if !matches!(scope_kind.as_str(), "holding" | "branch" | "department") {
        return Err(malformed());
    }
    let raw_assignments = data
        .get("assignments")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_roles = data
        .get("roles")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_assignments.len() > IAM_LIMIT + 1 || raw_roles.len() > IAM_LIMIT + 1 {
        return Err(malformed());
    }
    let mut assignments = Vec::with_capacity(raw_assignments.len());
    for row in raw_assignments {
        assignments.push(
            iam_assignment_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed iam assignment row".into()))?,
        );
    }
    let mut roles = Vec::with_capacity(raw_roles.len());
    let mut role_companies = Vec::with_capacity(raw_roles.len());
    for row in raw_roles {
        let (role, company_id) = iam_role_of(row)
            .ok_or_else(|| AdminError::Unavailable("malformed iam role row".into()))?;
        roles.push(role);
        role_companies.push(company_id);
    }
    let mut seen = std::collections::HashSet::new();
    if !assignments.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !roles.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    company_check(
        expected,
        assignments.iter().map(|row| row.company_id.as_str()),
        "company mismatch in iam assignment workspace",
    )?;
    let role_company = expected
        .or_else(|| assignments.first().map(|row| row.company_id.as_str()))
        .or_else(|| {
            role_companies
                .iter()
                .find(|company| company.as_str() != "*")
                .map(|company| company.as_str())
        });
    if role_companies
        .iter()
        .any(|company| company != "*" && Some(company.as_str()) != role_company)
    {
        return Err(AdminError::Unavailable(
            "company mismatch in iam assignment workspace".into(),
        ));
    }
    let current_assignment_id = req_text(data, "currentAssignmentId", 200)
        .ok_or_else(malformed)?;
    let current_user_id =
        req_text(data, "currentUserId", 200).ok_or_else(malformed)?;
    if (expected_assignment.is_some() && expected_user.is_none())
        || expected_assignment.is_some_and(|want| want != current_assignment_id)
        || expected_user.is_some_and(|want| want != current_user_id)
    {
        return Err(AdminError::Unavailable(
            "iam assignment actor mismatch".into(),
        ));
    }
    let groups = iam_groups_of(data, expected, role_company)?;
    Ok(IamWorkspace {
        assignments,
        roles,
        groups,
        evaluated_at,
        current_assignment_id,
        current_user_id,
        scope_kind,
        scope_node_id: opt_text(data, "scopeNodeId", 200).ok_or_else(malformed)?,
    })
}

fn iam_groups_of(
    data: &Value,
    expected: Option<&str>,
    derived: Option<&str>,
) -> Result<Vec<IamGroup>, AdminError> {
    let malformed = || AdminError::Unavailable("malformed iam group workspace".into());
    let Some(value) = data.get("groups") else {
        return Ok(Vec::new());
    };
    let raw_groups = value.as_array().ok_or_else(malformed)?;
    let company_id = match data.get("companyId") {
        None | Some(Value::Null) => derived
            .or(expected)
            .filter(|company_id| !company_id.is_empty() && *company_id != "*")
            .map(str::to_owned),
        Some(_) => match req_text(data, "companyId", 200) {
            Some(company_id)
                if expected.is_none_or(|want| want == company_id)
                    && derived.is_none_or(|want| want == company_id) =>
            {
                Some(company_id)
            }
            Some(_) => {
                return Err(AdminError::Unavailable(
                    "company mismatch in iam group workspace".into(),
                ));
            }
            None => return Err(malformed()),
        },
    };
    if raw_groups.len() > IAM_GROUP_LIMIT {
        return Err(malformed());
    }
    if raw_groups.is_empty() {
        return Ok(Vec::new());
    }
    let Some(company_id) = company_id else {
        return Err(malformed());
    };
    let mut groups = Vec::with_capacity(raw_groups.len());
    let mut seen = std::collections::HashSet::new();
    for row in raw_groups {
        let Some(group) = iam_group_of(row, &company_id) else {
            continue;
        };
        if !seen.insert(group.id.clone()) {
            return Err(malformed());
        }
        groups.push(group);
    }
    Ok(groups)
}

fn iam_group_of(row: &Value, company_id: &str) -> Option<IamGroup> {
    let connection_id = req_text(row, "connection_id", 200)?;
    let external_id = req_text(row, "external_id", 200)?;
    let name = opt_text(row, "name", 300).flatten().unwrap_or_default();
    Some(IamGroup {
        id: format!("{connection_id}:{external_id}"),
        connection_id,
        external_id,
        name,
        company_id: company_id.to_owned(),
    })
}

fn iam_group_in(
    data: &Value,
    expected: Option<&str>,
    id: &str,
) -> Result<Option<IamGroup>, AdminError> {
    let malformed = || AdminError::Unavailable("malformed iam group workspace".into());
    let company_id = req_text(data, "companyId", 200).ok_or_else(malformed)?;
    if expected.is_some_and(|want| want != company_id) {
        return Err(AdminError::Unavailable(
            "company mismatch in iam group workspace".into(),
        ));
    }
    let raw_groups = data
        .get("groups")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut found = None;
    for row in raw_groups.iter().take(IAM_GROUP_LIMIT) {
        let Some(group) = iam_group_of(row, &company_id) else {
            continue;
        };
        if group.id != id {
            continue;
        }
        if found.is_some() {
            return Err(malformed());
        }
        found = Some(group);
    }
    if found.is_none() && raw_groups.len() > IAM_GROUP_LIMIT {
        return Err(malformed());
    }
    Ok(found)
}

fn iam_user_id_of(user_id: &str) -> Result<&str, AdminError> {
    let user_id = user_id.trim();
    if user_id.is_empty() {
        return Err(AdminError::Invalid("user id is required".into()));
    }
    if user_id.chars().count() > 200
        || !user_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    {
        return Err(AdminError::Invalid("user id is invalid".into()));
    }
    Ok(user_id)
}

fn invitation_id_of(value: &str) -> Result<&str, AdminError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AdminError::Invalid("id is required".into()));
    }
    if value.chars().count() > INVITATION_ID_LIMIT
        || !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    {
        return Err(AdminError::Invalid("id is invalid".into()));
    }
    Ok(value)
}

pub fn invite_date_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(|b| b.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let Ok(year) = value[0..4].parse::<i64>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<i64>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<i64>() else {
        return false;
    };
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    day <= max_day
}

fn invite_draft_checked(draft: &InviteDraft) -> Result<InviteDraft, AdminError> {
    let role = draft.role.trim();
    if !INVITE_ROLES.contains(&role) {
        return Err(AdminError::Invalid("invite role is invalid".into()));
    }
    let scope = draft.scope.trim();
    if !matches!(scope, "holding" | "branch" | "department") {
        return Err(AdminError::Invalid("invite scope is invalid".into()));
    }
    let expires_at = draft.expires_at.trim();
    if !invite_date_ok(expires_at) {
        return Err(AdminError::Invalid(
            "invite expiry must be a YYYY-MM-DD date".into(),
        ));
    }
    if role == "it_admin" && scope != "holding" {
        return Err(AdminError::Invalid(
            "IT administrators require company scope.".into(),
        ));
    }
    Ok(InviteDraft {
        role: role.to_owned(),
        scope: scope.to_owned(),
        expires_at: expires_at.to_owned(),
    })
}

fn account_invitation_of(row: &Value) -> Option<AccountInvitation> {
    Some(AccountInvitation {
        id: req_text(row, "id", INVITATION_ID_LIMIT)?,
        person_id: req_text(row, "person_id", INVITATION_ID_LIMIT)?,
        email: req_text(row, "email", 320)?,
        status: req_text(row, "status", 32)?,
        expires_at: req_int(row, "expires_at", 1)?,
        delivery_state: opt_text(row, "delivery_state", 64)?,
        attempts: opt_int(row, "attempts")?,
        error: opt_message(row, "error")?,
        sent_at: opt_int(row, "sent_at")?,
    })
}

fn account_invitations_of(body: &str) -> Result<Vec<AccountInvitation>, AdminError> {
    let malformed = || AdminError::Unavailable("malformed account invitation list".into());
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let raw = root
        .get("invitations")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw.len() > INVITATION_LIMIT {
        return Err(malformed());
    }
    let mut invitations = Vec::with_capacity(raw.len());
    for row in raw {
        invitations.push(account_invitation_of(row).ok_or_else(|| {
            AdminError::Unavailable("malformed account invitation row".into())
        })?);
    }
    Ok(invitations)
}

fn invite_receipt_of(data: &Value) -> Result<InviteReceipt, AdminError> {
    let malformed = || AdminError::Unavailable("malformed account invitation receipt".into());
    let invitation_id = req_text(data, "id", INVITATION_ID_LIMIT).ok_or_else(malformed)?;
    let review_id = req_text(data, "reviewId", INVITATION_ID_LIMIT).ok_or_else(malformed)?;
    let expires_at = req_int(data, "expiresAt", 1).ok_or_else(malformed)?;
    let delivery_state = req_text(data, "deliveryState", 32).ok_or_else(malformed)?;
    if delivery_state != "awaiting_approval" {
        return Err(AdminError::Unavailable(
            "account invitation receipt mismatch".into(),
        ));
    }
    Ok(InviteReceipt {
        invitation_id,
        review_id,
        expires_at,
    })
}

fn invitation_receipt_of(
    data: &Value,
    invitation_id: &str,
    expected_status: &str,
) -> Result<InvitationReceipt, AdminError> {
    let malformed = || AdminError::Unavailable("malformed invitation receipt".into());
    let got_id = req_text(data, "id", INVITATION_ID_LIMIT).ok_or_else(malformed)?;
    if got_id != invitation_id {
        return Err(AdminError::Unavailable(
            "invitation receipt id mismatch".into(),
        ));
    }
    let status = req_text(data, "status", 32).ok_or_else(malformed)?;
    if status != expected_status {
        return Err(AdminError::Unavailable(
            "invitation receipt status mismatch".into(),
        ));
    }
    Ok(InvitationReceipt {
        invitation_id: got_id,
        status,
    })
}

fn iam_user_change_of(
    data: &Value,
    action: IamUserAction,
    user_id: &str,
    key: &str,
) -> Result<IamUserChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed iam user access change row".into());
    match action {
        IamUserAction::Suspend => {
            if data.get("suspended").and_then(Value::as_bool) != Some(true) {
                return Err(AdminError::Unavailable(
                    "iam user suspend receipt mismatch".into(),
                ));
            }
            Ok(IamUserChange::Suspended {
                user_id: user_id.to_owned(),
            })
        }
        IamUserAction::Restore => {
            let review_id = req_text(data, "id", 200).ok_or_else(malformed)?;
            if review_id != format!("iam-review-{key}") {
                return Err(AdminError::Unavailable(
                    "iam user restore review mismatch".into(),
                ));
            }
            let status = req_text(data, "status", 32).ok_or_else(malformed)?;
            if status != "pending" {
                return Err(AdminError::Unavailable(
                    "iam user restore status mismatch".into(),
                ));
            }
            let message = req_text(data, "message", 200).ok_or_else(malformed)?;
            if message != "Submitted for independent review." {
                return Err(AdminError::Unavailable(
                    "iam user restore message mismatch".into(),
                ));
            }
            Ok(IamUserChange::RestoreProposed {
                user_id: user_id.to_owned(),
                review_id,
            })
        }
        IamUserAction::RevokeSessions => {
            let revoked =
                req_int(data, "revoked", 0).ok_or_else(malformed)?;
            if revoked > IAM_USER_SESSIONS_LIMIT {
                return Err(AdminError::Unavailable(
                    "iam user sessions receipt mismatch".into(),
                ));
            }
            let message = req_text(data, "message", 200).ok_or_else(malformed)?;
            if message != "Company sessions revoked. The user must sign in again." {
                return Err(AdminError::Unavailable(
                    "iam user sessions message mismatch".into(),
                ));
            }
            Ok(IamUserChange::SessionsRevoked {
                user_id: user_id.to_owned(),
                revoked,
            })
        }
    }
}

fn iam_change_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<IamChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed iam assignment change row".into());
    let got_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    if got_id != id {
        return Err(AdminError::Unavailable(
            "iam assignment change id mismatch".into(),
        ));
    }
    let status = req_text(data, "status", 16).ok_or_else(malformed)?;
    if status != "revoked" {
        return Err(AdminError::Unavailable(
            "iam assignment change status mismatch".into(),
        ));
    }
    let version = req_int(data, "version", 1).ok_or_else(malformed)?;
    if version != expected_version.saturating_add(1) {
        return Err(AdminError::Unavailable(
            "iam assignment change version mismatch".into(),
        ));
    }
    Ok(IamChange {
        id: got_id,
        status,
        version,
    })
}

fn iam_role_tokens(values: &[String], allow_empty: bool) -> Option<Vec<String>> {
    if values.len() > IAM_ROLE_PERMISSION_LIMIT {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let value = value.trim();
        if value.is_empty()
            || value.encode_utf16().count() > IAM_ROLE_ID_LIMIT
            || value.chars().any(char::is_control)
        {
            return None;
        }
        out.push(value.to_owned());
    }
    out.sort();
    out.dedup();
    if !allow_empty && out.is_empty() {
        return None;
    }
    Some(out)
}

fn iam_role_draft_checked(draft: &IamRoleDraft) -> Result<IamRoleDraft, AdminError> {
    let invalid = || AdminError::Invalid("iam role save is invalid".into());
    let name = draft.name.trim();
    if !(2..=IAM_ROLE_NAME_LIMIT).contains(&name.encode_utf16().count())
        || name.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    if !(0..=IAM_VERSION_LIMIT).contains(&draft.expected_version) {
        return Err(invalid());
    }
    let id = match &draft.id {
        None => None,
        Some(id) => {
            let id = id.trim();
            if id.is_empty()
                || id.encode_utf16().count() > IAM_ROLE_ID_LIMIT
                || id.chars().any(char::is_control)
                || !id.starts_with("custom_")
            {
                return Err(invalid());
            }
            Some(id.to_owned())
        }
    };
    if id.is_none() && draft.expected_version != 0 {
        return Err(invalid());
    }
    let permissions = iam_role_tokens(&draft.permissions, false).ok_or_else(invalid)?;
    let grantable_permissions =
        iam_role_tokens(&draft.grantable_permissions, true).ok_or_else(invalid)?;
    let mut scopes = iam_role_tokens(&draft.scopes, false).ok_or_else(invalid)?;
    if scopes
        .iter()
        .any(|scope| !matches!(scope.as_str(), "holding" | "branch" | "department"))
    {
        return Err(invalid());
    }
    scopes.dedup();
    let reason = draft.reason.trim();
    if !(3..=IAM_REASON_LIMIT).contains(&reason.encode_utf16().count())
        || reason.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    Ok(IamRoleDraft {
        id,
        name: name.to_owned(),
        expected_version: draft.expected_version,
        permissions,
        grantable_permissions,
        scopes,
        reason: reason.to_owned(),
    })
}

fn iam_role_save_receipt_of(
    data: &Value,
    draft: &IamRoleDraft,
    key: &str,
) -> Result<IamRoleSaveReceipt, AdminError> {
    let malformed = || AdminError::Unavailable("malformed iam role save receipt".into());
    let review_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    if review_id != format!("iam-review-{key}") {
        return Err(AdminError::Unavailable(
            "iam role save review mismatch".into(),
        ));
    }
    let status = req_text(data, "status", 16).ok_or_else(malformed)?;
    if status != "pending" {
        return Err(AdminError::Unavailable(
            "iam role save status mismatch".into(),
        ));
    }
    let message = req_text(data, "message", 200).ok_or_else(malformed)?;
    if message != "Submitted for independent review." {
        return Err(AdminError::Unavailable(
            "iam role save message mismatch".into(),
        ));
    }
    let role_id = req_text(data, "roleId", IAM_ROLE_ID_LIMIT).ok_or_else(malformed)?;
    match &draft.id {
        Some(want) if role_id != *want => {
            return Err(AdminError::Unavailable(
                "iam role save role mismatch".into(),
            ));
        }
        None if !role_id.starts_with("custom_") => {
            return Err(AdminError::Unavailable(
                "iam role save role mismatch".into(),
            ));
        }
        _ => {}
    }
    let revision = req_int(data, "revision", 1).ok_or_else(malformed)?;
    if revision > IAM_VERSION_LIMIT {
        return Err(malformed());
    }
    let affected = data.get("affected").and_then(Value::as_array).ok_or_else(malformed)?;
    if affected
        .iter()
        .any(|row| !matches!(row.as_str(), Some(value) if text(value, 200)))
    {
        return Err(malformed());
    }
    Ok(IamRoleSaveReceipt {
        review_id,
        role_id,
        revision,
    })
}

fn iam_review_draft_checked(draft: &IamReviewDraft) -> Result<IamReviewDraft, AdminError> {
    if !(1..=IAM_VERSION_LIMIT).contains(&draft.expected_version) {
        return Err(AdminError::Invalid(
            "review version must be positive".into(),
        ));
    }
    let reason = draft.reason.trim();
    if !(3..=IAM_REASON_LIMIT).contains(&reason.encode_utf16().count())
        || reason.chars().any(char::is_control)
    {
        return Err(AdminError::Invalid("Provide an IAM review reason.".into()));
    }
    Ok(IamReviewDraft {
        expected_version: draft.expected_version,
        decision: draft.decision,
        reason: reason.to_owned(),
    })
}

fn iam_review_receipt_of(
    data: &Value,
    review_id: &str,
    decision: IamReviewDecision,
) -> Result<IamReviewReceipt, AdminError> {
    let malformed = || AdminError::Unavailable("malformed iam review receipt".into());
    let id = req_text(data, "id", 200).ok_or_else(malformed)?;
    if id != review_id {
        return Err(AdminError::Unavailable(
            "iam review receipt id mismatch".into(),
        ));
    }
    let status = req_text(data, "status", 16).ok_or_else(malformed)?;
    if status != decision.status() {
        return Err(AdminError::Unavailable(
            "iam review receipt status mismatch".into(),
        ));
    }
    Ok(IamReviewReceipt { id, status })
}

fn technology_application_of(row: &Value) -> Option<TechnologyApplication> {
    let source_kind = req_text(row, "source_kind", 16)?;
    if !matches!(source_kind.as_str(), "position" | "supplemental") {
        return None;
    }
    let valid_from = req_int(row, "valid_from", 0)?;
    let valid_until = req_int(row, "valid_until", 0)?;
    if valid_until <= valid_from {
        return None;
    }
    let ended_at = opt_int(row, "ended_at")?;
    if ended_at.is_some_and(|ended| ended < valid_from) {
        return None;
    }
    let active = row.get("active")?.as_bool()?;
    if active && ended_at.is_some() {
        return None;
    }
    Some(TechnologyApplication {
        id: req_text(row, "id", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        person_id: req_text(row, "person_id", 200)?,
        engagement_id: req_text(row, "engagement_id", 200)?,
        position_id: opt_text(row, "position_id", 200)?,
        package_id: req_text(row, "package_id", 200)?,
        package_revision: req_int(row, "package_revision", 1)?,
        source_kind,
        valid_from,
        valid_until,
        ended_at,
        created_at: req_int(row, "created_at", 0)?,
        active,
    })
}

fn technology_operation_of(row: &Value) -> Option<TechnologyOperation> {
    let status = req_text(row, "status", 16)?;
    if !matches!(
        status.as_str(),
        "pending_review" | "queued" | "running" | "retry" | "completed" | "blocked" | "rejected"
    ) {
        return None;
    }
    let steps = row.get("steps")?.as_array()?;
    if steps.len() > 1000 {
        return None;
    }
    let version = req_int(row, "version", 1)?;
    if version > TECH_VERSION_LIMIT {
        return None;
    }
    Some(TechnologyOperation {
        id: req_text(row, "id", 200)?,
        status,
        version,
        last_error: opt_text(row, "last_error", 200)?,
        created_at: req_int(row, "created_at", 0)?,
        reviews_pending: req_int(row, "reviewsPending", 0)?,
    })
}

fn technology_workspace_of(
    data: &Value,
    company: &str,
) -> Result<TechnologyWorkspace, AdminError> {
    let malformed = || AdminError::Unavailable("malformed technology workspace".into());
    let object = data.as_object().ok_or_else(malformed)?;
    if object.len() != 2
        || !["applications", "operations"]
            .iter()
            .all(|key| object.contains_key(*key))
    {
        return Err(malformed());
    }
    let raw_applications = data
        .get("applications")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_operations = data
        .get("operations")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_applications.len() > TECH_LIMIT || raw_operations.len() > TECH_OPERATION_LIMIT {
        return Err(malformed());
    }
    let mut applications = Vec::with_capacity(raw_applications.len());
    for row in raw_applications {
        applications.push(technology_application_of(row).ok_or_else(|| {
            AdminError::Unavailable("malformed technology application row".into())
        })?);
    }
    let mut operations = Vec::with_capacity(raw_operations.len());
    for row in raw_operations {
        operations.push(technology_operation_of(row).ok_or_else(|| {
            AdminError::Unavailable("malformed technology operation row".into())
        })?);
    }
    let mut seen = std::collections::HashSet::new();
    if !applications.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !operations.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    company_check(
        Some(company),
        applications.iter().map(|row| row.company_id.as_str()),
        "company mismatch in technology workspace",
    )?;
    Ok(TechnologyWorkspace {
        applications,
        operations,
    })
}

fn directory_work_job_of(row: &Value) -> Option<DirectoryWorkJob> {
    let status = req_text(row, "status", 16)?;
    if !matches!(
        status.as_str(),
        "pending_review"
            | "queued"
            | "running"
            | "retry"
            | "completed"
            | "blocked"
            | "rejected"
            | "cancelled"
    ) {
        return None;
    }
    let definition = row.get("definition")?;
    let action_kind = req_text(
        definition.get("action")?,
        "kind",
        TECH_FIELD_NAME_LIMIT,
    )?;
    if !matches!(
        action_kind.as_str(),
        "account.create"
            | "account.update"
            | "account.disable"
            | "account.enable"
            | "group.create"
            | "group.members"
            | "ou.create"
            | "ou.update"
            | "object.move"
            | "gpo.publish"
            | "gpo.link"
            | "gpo.order"
            | "gpo.inheritance"
            | "gpo.filter"
    ) {
        return None;
    }
    let reason = match definition.get("reason") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) if message_text(value) => value.clone(),
        Some(_) => return None,
    };
    let approval_mode = opt_text(row, "approval_mode", 16)?;
    if approval_mode
        .as_deref()
        .is_some_and(|mode| !matches!(mode, "direct" | "reviewed"))
    {
        return None;
    }
    let version = req_int(row, "version", 1)?;
    if version > TECH_VERSION_LIMIT {
        return None;
    }
    let mut steps = Vec::new();
    if let Some(raw_steps) = row.get("steps") {
        if !raw_steps.is_null() {
            let raw_steps = raw_steps.as_array()?;
            if raw_steps.len() > 1000 {
                return None;
            }
            for step in raw_steps {
                steps.push(DirectoryWorkStep {
                    index: req_int(step, "index", 0)?,
                    status: req_text(step, "status", 16)?,
                });
            }
        }
    }
    Some(DirectoryWorkJob {
        id: req_text(row, "id", 200)?,
        connection_id: req_text(row, "connection_id", 200)?,
        status,
        version,
        action_kind,
        reason,
        last_error: opt_text(row, "last_error", 200)?,
        review_id: opt_text(row, "review_id", 200)?,
        approval_mode,
        created_at: req_int(row, "created_at", 0)?,
        steps,
    })
}

fn directory_work_of(data: &Value) -> Result<DirectoryWork, AdminError> {
    let malformed = || AdminError::Unavailable("malformed directory work".into());
    let object = data.as_object().ok_or_else(malformed)?;
    if object.len() != 6
        || !["cases", "connections", "jobs", "canApply", "canManage", "canReview"]
            .iter()
            .all(|key| object.contains_key(*key))
    {
        return Err(malformed());
    }
    let raw_jobs = data
        .get("jobs")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_jobs.len() > TECH_OPERATION_LIMIT {
        return Err(malformed());
    }
    let mut jobs = Vec::with_capacity(raw_jobs.len());
    for row in raw_jobs {
        jobs.push(directory_work_job_of(row).ok_or_else(|| {
            AdminError::Unavailable("malformed directory work job".into())
        })?);
    }
    let mut seen = std::collections::HashSet::new();
    if !jobs.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    Ok(DirectoryWork {
        jobs,
        can_apply: data
            .get("canApply")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?,
        can_manage: data
            .get("canManage")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?,
        can_review: data
            .get("canReview")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?,
    })
}

fn entry_opt_slug(scope: &Value, key: &str) -> Option<Option<String>> {
    match scope.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) if text(value, 200) => Some(Some(value.clone())),
        _ => None,
    }
}

fn entry_component_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => encoded.push(byte as char),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn entry_form_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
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

fn entry_query_pairs(query: &str) -> Option<Vec<(String, String)>> {
    if query.is_empty() {
        return Some(Vec::new());
    }
    query
        .split('&')
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            Some((entry_form_decode(name)?, entry_form_decode(value)?))
        })
        .collect()
}

fn entry_target_safe(target: &str) -> bool {
    if target.chars().any(|ch| ch <= ' ') {
        return false;
    }
    let pathname = target.split(['?', '#']).next().unwrap_or_default();
    if pathname.contains('\\') {
        return false;
    }
    let bytes = pathname.as_bytes();
    !bytes.windows(3).any(|window| {
        window[0] == b'%'
            && window[1].is_ascii_hexdigit()
            && window[2].is_ascii_hexdigit()
            && (window[1] == b'0'
                || window[1] == b'1'
                || (window[1] == b'2' && window[2].to_ascii_lowercase() == b'f')
                || (window[1] == b'5' && window[2].to_ascii_lowercase() == b'c'))
    })
}

fn admin_entry_key_bound(key: &str, company_id: &str, target: &str) -> bool {
    let launch = if let Some(rest) = key.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if authority.is_empty() || authority.contains('@') {
            return false;
        }
        let Some(query) = rest
            .get(authority.len()..)
            .unwrap_or_default()
            .strip_prefix("/sso/start?")
        else {
            return false;
        };
        let Some(pairs) = entry_query_pairs(query) else {
            return false;
        };
        if pairs.len() != 1 || pairs[0].0 != "next" {
            return false;
        }
        pairs.into_iter().next().map(|(_, value)| value)
    } else if key.starts_with('/') && !key.starts_with("//") {
        Some(key.to_owned())
    } else {
        None
    };
    let Some(launch) = launch else {
        return false;
    };
    let Some(query) = launch.strip_prefix("/admin/launch?") else {
        return false;
    };
    let Some(pairs) = entry_query_pairs(query) else {
        return false;
    };
    pairs.len() == 2
        && pairs[0].0 == "companyId"
        && pairs[0].1 == company_id
        && pairs[1].0 == "next"
        && pairs[1].1 == target
}

fn admin_entry_choice_of(row: &Value) -> Option<AdminEntryChoice> {
    let key = req_text(row, "key", 4096)?;
    if key.starts_with("//")
        || key.contains('#')
        || !(key.starts_with("https://") || key.starts_with('/'))
        || key
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '\\' || ch.is_control() || ch == '\u{7f}')
    {
        return None;
    }
    let scope = row.get("scope")?;
    let holding_slug = req_text(scope, "holdingSlug", 200)?;
    let scope_kind = req_text(scope, "kind", 16)?;
    let branch_slug = entry_opt_slug(scope, "branchSlug")?;
    let department_slug = entry_opt_slug(scope, "departmentSlug")?;
    let holding = entry_component_encode(&holding_slug);
    let base = match scope_kind.as_str() {
        "holding" => {
            if branch_slug.is_some() || department_slug.is_some() {
                return None;
            }
            format!("/holdings/{holding}")
        }
        "branch" => {
            let branch = branch_slug.as_ref()?;
            if department_slug.is_some() {
                return None;
            }
            format!(
                "/holdings/{holding}/branches/{}",
                entry_component_encode(branch)
            )
        }
        "department" => {
            let department = department_slug.as_ref()?;
            let department = entry_component_encode(department);
            match &branch_slug {
                Some(branch) => format!(
                    "/holdings/{holding}/branches/{}/departments/{department}",
                    entry_component_encode(branch)
                ),
                None => format!("/holdings/{holding}/departments/{department}"),
            }
        }
        _ => return None,
    };
    let management = row.get("management")?.as_bool()?;
    if management && !(scope_kind == "holding" && holding_slug == "erpx") {
        return None;
    }
    let target = req_text(row, "target", 2000)?;
    if !entry_target_safe(&target) {
        return None;
    }
    let destination = if management {
        "erpx-management"
    } else {
        "administration"
    };
    let expected = format!("{base}/{destination}");
    if target != expected
        && !target
            .strip_prefix(expected.as_str())
            .is_some_and(|rest| rest.starts_with('/'))
    {
        return None;
    }
    let company_id = req_text(row, "companyId", 128)?;
    if !admin_entry_key_bound(&key, &company_id, &target) {
        return None;
    }
    Some(AdminEntryChoice {
        key,
        label: req_text(row, "label", 500)?,
        holding: req_text(row, "holding", 200)?,
        company: req_text(row, "company", 200)?,
        workspace: req_text(row, "workspace", 200)?,
        holding_slug,
        branch_slug,
        department_slug,
        company_id,
        management,
        target,
    })
}

fn admin_entry_choices_of(
    data: &Value,
    user_id: Option<&str>,
) -> Result<Vec<AdminEntryChoice>, AdminError> {
    let malformed = || AdminError::Unavailable("malformed admin entry choices".into());
    let expected = user_id
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AdminError::Unavailable("admin entry user mismatch".into()))?;
    if data
        .get("user")
        .and_then(|user| user.get("id"))
        .and_then(Value::as_str)
        != Some(expected)
    {
        return Err(AdminError::Unavailable(
            "admin entry user mismatch".into(),
        ));
    }
    let rows = data
        .get("workspaces")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > ADMIN_ENTRY_LIMIT {
        return Err(malformed());
    }
    let mut choices = Vec::new();
    for row in rows {
        let product_id = req_text(row, "productId", 100).ok_or_else(malformed)?;
        if product_id != "admin" {
            continue;
        }
        if req_text(row, "kind", 16).ok_or_else(malformed)? != "admin" {
            continue;
        }
        choices.push(admin_entry_choice_of(row).ok_or_else(malformed)?);
    }
    let mut seen = std::collections::HashSet::new();
    if !choices.iter().all(|choice| seen.insert(choice.key.as_str())) {
        return Err(malformed());
    }
    Ok(choices)
}

fn work_role_option_of(row: &Value) -> Option<WorkRoleOption> {
    Some(WorkRoleOption {
        assignment_id: req_text(row, "id", 128)?,
        assignment_version: req_int(row, "version", 1)
            .filter(|version| *version <= 9_007_199_254_740_991)?,
        label: req_text(row, "label", 500)?,
        role: req_text(row, "role", 100)?,
        href: req_text(row, "href", 2000)?,
    })
}

fn work_role_choices_of(data: &Value, company_id: &str) -> Option<WorkRoleChoices> {
    if data.get("companyId")?.as_str()? != company_id {
        return None;
    }
    let revision = data.get("revision")?.as_i64()?;
    if !(0..=9_007_199_254_740_991).contains(&revision) {
        return None;
    }
    let valid = data.get("valid")?.as_bool()?;
    let rows = data.get("options")?.as_array()?;
    let mut options = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();
    for row in rows {
        match row.get("companyId").and_then(Value::as_str) {
            Some(seen) if seen == company_id => {}
            Some(_) => continue,
            None => return None,
        }
        let option = work_role_option_of(row)?;
        if !seen_ids.insert(option.assignment_id.clone()) {
            return None;
        }
        options.push(option);
    }
    let (selected_id, selected_version) = if valid {
        let selected_id = req_text(data, "assignmentId", 128)?;
        let selected_version = data.get("assignmentVersion")?.as_i64()?;
        if !work_role_id_ok(&selected_id)
            || !(1..=9_007_199_254_740_991).contains(&selected_version)
            || !options.iter().any(|option| {
                option.assignment_id == selected_id
                    && option.assignment_version == selected_version
            })
        {
            return None;
        }
        (Some(selected_id), Some(selected_version))
    } else {
        if data
            .get("assignmentId")
            .is_some_and(|value| !value.is_null())
            || data
                .get("assignmentVersion")
                .is_some_and(|value| !value.is_null())
        {
            return None;
        }
        (None, None)
    };
    let options: Vec<WorkRoleOption> = options
        .into_iter()
        .filter(|option| work_role_admin_href_ok(&option.href))
        .collect();
    let valid = match (&selected_id, selected_version) {
        (Some(id), Some(version)) => options
            .iter()
            .any(|option| &option.assignment_id == id && option.assignment_version == version),
        _ => false,
    };
    let (selected_id, selected_version) = if valid {
        (selected_id, selected_version)
    } else {
        (None, None)
    };
    Some(WorkRoleChoices {
        company_id: company_id.to_owned(),
        revision,
        selected_id,
        selected_version,
        valid,
        options,
    })
}

fn work_role_selected_of(
    data: &Value,
    company_id: &str,
    requested_id: &str,
) -> Option<WorkRoleSelected> {
    if data.get("companyId")?.as_str()? != company_id {
        return None;
    }
    let assignment_id = req_text(data, "assignmentId", 128)?;
    if assignment_id.as_str() != requested_id {
        return None;
    }
    if data.get("appliesToWorkspace") != Some(&Value::Bool(true)) {
        return None;
    }
    let revision = data.get("revision")?.as_i64()?;
    let href = req_text(data, "href", 2000)?;
    if !work_role_id_ok(&assignment_id)
        || !(0..=9_007_199_254_740_991).contains(&revision)
        || !work_role_href_ok(&href)
        || !work_role_admin_href_ok(&href)
    {
        return None;
    }
    Some(WorkRoleSelected {
        assignment_id,
        revision,
        href,
        company_id: company_id.to_owned(),
    })
}

fn org_bounded_text(row: &Value, key: &str, max: usize) -> Option<String> {
    let value = row.get(key)?.as_str()?;
    (value.chars().count() <= max
        && !value
            .chars()
            .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}')))
    .then(|| value.to_owned())
}

fn org_bounded_opt_text(row: &Value, key: &str, max: usize) -> Option<Option<String>> {
    match row.get(key)? {
        Value::Null => Some(None),
        Value::String(_) => org_bounded_text(row, key, max).map(Some),
        _ => None,
    }
}

fn org_flag(row: &Value, key: &str) -> Option<bool> {
    match row.get(key)?.as_i64()? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn technology_organization_person_of(row: &Value) -> Option<TechnologyOrganizationPerson> {
    let raw_issues = row.get("issues")?.as_array()?;
    if raw_issues.len() > 20 {
        return None;
    }
    let mut issues = Vec::with_capacity(raw_issues.len());
    for item in raw_issues {
        issues.push(item.as_str().filter(|value| text(value, 400))?.to_owned());
    }
    let level_number = opt_int(row, "level_number")?;
    if level_number == Some(0) {
        return None;
    }
    Some(TechnologyOrganizationPerson {
        person_id: req_text(row, "person_id", 200)?,
        user_id: opt_text(row, "user_id", 200)?,
        legal_name: req_text(row, "legal_name", 300)?,
        email: org_bounded_opt_text(row, "email", 320)?,
        engagement_id: req_text(row, "engagement_id", 200)?,
        engagement_version: req_int(row, "engagement_version", 1)?,
        person_version: req_int(row, "person_version", 1)?,
        company_id: req_text(row, "company_id", 200)?,
        branch_id: opt_text(row, "branch_id", 200)?,
        department_id: opt_text(row, "department_id", 200)?,
        position_id: opt_text(row, "position_id", 200)?,
        manager_person_id: opt_text(row, "manager_person_id", 200)?,
        level_id: opt_text(row, "level_id", 200)?,
        level_number,
        level_name: org_bounded_opt_text(row, "level_name", 120)?,
        status: req_text(row, "status", 40)?,
        person_status: req_text(row, "person_status", 40)?,
        start_date: org_bounded_text(row, "start_date", 20)?,
        end_date: org_bounded_opt_text(row, "end_date", 20)?,
        job_title: org_bounded_text(row, "job_title", 200)?,
        issues,
    })
}

fn technology_organization_position_of(row: &Value) -> Option<TechnologyOrganizationPosition> {
    let requirements = match row.get("requirements") {
        None | Some(Value::Null) => None,
        Some(Value::String(value))
            if value.chars().count() <= 4000
                && !value
                    .chars()
                    .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}')) =>
        {
            Some(value.clone())
        }
        _ => return None,
    };
    Some(TechnologyOrganizationPosition {
        id: req_text(row, "id", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        branch_id: opt_text(row, "branch_id", 200)?,
        department_id: opt_text(row, "department_id", 200)?,
        title: req_text(row, "title", 200)?,
        level_id: req_text(row, "level_id", 200)?,
        level_number: req_int(row, "level_number", 1)?,
        reports_to_position_id: opt_text(row, "reports_to_position_id", 200)?,
        requirements,
        is_ceo: org_flag(row, "is_ceo")?,
        roster_required: org_flag(row, "roster_required")?,
        active: org_flag(row, "active")?,
        version: req_int(row, "version", 1)?,
    })
}

fn technology_organization_node_of(row: &Value) -> Option<TechnologyOrganizationNode> {
    Some(TechnologyOrganizationNode {
        id: req_text(row, "id", 200)?,
        kind: req_text(row, "kind", 40)?,
        slug: req_text(row, "slug", 80)?,
        display_name: req_text(row, "display_name", 120)?,
        branch_id: opt_text(row, "branch_id", 200)?,
        status: req_text(row, "status", 20)?,
        hierarchy_revision: req_int(row, "hierarchy_revision", 1)?,
    })
}

fn technology_organization_level_of(row: &Value) -> Option<TechnologyOrganizationLevel> {
    Some(TechnologyOrganizationLevel {
        id: req_text(row, "id", 200)?,
        name: req_text(row, "name", 120)?,
        level_number: req_int(row, "level_number", 1)?,
    })
}

fn technology_organization_of(
    data: &Value,
    company: &str,
    actor: Option<&str>,
) -> Result<TechnologyOrganizationWorkspace, AdminError> {
    let malformed = || AdminError::Unavailable("malformed technology organization".into());
    let object = data.as_object().ok_or_else(malformed)?;
    if object.len() != 7
        || !["positions", "people", "nodes", "levels", "canManage", "canMovePeople", "actorId"]
            .iter()
            .all(|key| object.contains_key(*key))
    {
        return Err(malformed());
    }
    let actor_id = req_text(data, "actorId", 200).ok_or_else(malformed)?;
    if actor != Some(actor_id.as_str()) {
        return Err(AdminError::Unavailable(
            "technology organization actor mismatch".into(),
        ));
    }
    let can_manage = data
        .get("canManage")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let can_move_people = data
        .get("canMovePeople")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let raw_people = data
        .get("people")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_positions = data
        .get("positions")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_nodes = data
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_levels = data
        .get("levels")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_people.len() > TECH_ORG_ROW_LIMIT
        || raw_positions.len() > TECH_ORG_ROW_LIMIT
        || raw_nodes.len() > TECH_ORG_ROW_LIMIT
        || raw_levels.len() > TECH_ORG_LEVEL_LIMIT
    {
        return Err(malformed());
    }
    let mut people = Vec::with_capacity(raw_people.len());
    for row in raw_people {
        people.push(technology_organization_person_of(row).ok_or_else(|| {
            AdminError::Unavailable("malformed technology organization person".into())
        })?);
    }
    let mut positions = Vec::with_capacity(raw_positions.len());
    for row in raw_positions {
        positions.push(technology_organization_position_of(row).ok_or_else(|| {
            AdminError::Unavailable("malformed technology organization position".into())
        })?);
    }
    let mut nodes = Vec::with_capacity(raw_nodes.len());
    for row in raw_nodes {
        nodes.push(technology_organization_node_of(row).ok_or_else(|| {
            AdminError::Unavailable("malformed technology organization node".into())
        })?);
    }
    let mut levels = Vec::with_capacity(raw_levels.len());
    for row in raw_levels {
        levels.push(technology_organization_level_of(row).ok_or_else(|| {
            AdminError::Unavailable("malformed technology organization level".into())
        })?);
    }
    let mut seen = std::collections::HashSet::new();
    if !people.iter().all(|row| seen.insert(row.engagement_id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !positions.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !nodes.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !levels.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    company_check(
        Some(company),
        people
            .iter()
            .map(|row| row.company_id.as_str())
            .chain(positions.iter().map(|row| row.company_id.as_str())),
        "company mismatch in technology organization",
    )?;
    Ok(TechnologyOrganizationWorkspace {
        company_id: company.to_owned(),
        actor_id,
        can_manage,
        can_move_people,
        people,
        positions,
        nodes,
        levels,
    })
}

fn tech_text_list(row: &Value, key: &str, max_items: usize, max_chars: usize) -> Option<Vec<String>> {
    let values = row.get(key)?.as_array()?;
    if values.len() > max_items {
        return None;
    }
    let mut out = Vec::with_capacity(values.len());
    for value in values {
        let item = value.as_str()?;
        if item.chars().count() > max_chars
            || item
                .chars()
                .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}'))
        {
            return None;
        }
        out.push(item.to_owned());
    }
    Some(out)
}

fn tech_name(row: &Value, key: &str) -> Option<String> {
    let value = row.get(key)?.as_str()?;
    if value.chars().count() > 300
        || value
            .chars()
            .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}'))
    {
        return None;
    }
    Some(value.to_owned())
}

fn tech_employee_of(row: &Value) -> Option<PreviewEmployee> {
    Some(PreviewEmployee {
        id: req_text(row, "id", 200)?,
        name: tech_name(row, "name")?,
        package_name: tech_name(row, "packageName")?,
        revision: req_int(row, "revision", 0)?,
        added: tech_text_list(row, "added", 1000, 2000)?,
        removed: tech_text_list(row, "removed", 1000, 2000)?,
        retained: tech_text_list(row, "retained", 1000, 2000)?,
        reviews: req_int(row, "reviews", 0)?,
    })
}

fn provisioning_preview_of(data: &Value) -> Result<ProvisioningPreview, AdminError> {
    let malformed = || AdminError::Unavailable("malformed provisioning preview".into());
    let token = digest(data, "token").ok_or_else(malformed)?;
    let raw_employees = data
        .get("employees")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_employees.len() > TECH_ENGAGEMENT_LIMIT {
        return Err(malformed());
    }
    let mut employees = Vec::with_capacity(raw_employees.len());
    for row in raw_employees {
        employees.push(
            tech_employee_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed provisioning employee".into()))?,
        );
    }
    let mut seen = std::collections::HashSet::new();
    if !employees.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    let warnings = tech_text_list(data, "warnings", 100, 2000).ok_or_else(malformed)?;
    Ok(ProvisioningPreview {
        token,
        employees,
        warnings,
    })
}

fn provisioning_reviews(data: &Value) -> Option<Vec<String>> {
    tech_text_list(data, "reviews", 1000, 200)
}

fn provisioning_apply_of(data: &Value) -> Result<ProvisioningChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed provisioning apply row".into());
    let id = req_text(data, "id", 200).ok_or_else(malformed)?;
    let status = req_text(data, "status", 16).ok_or_else(malformed)?;
    if status != "queued" {
        return Err(AdminError::Unavailable(
            "provisioning apply status mismatch".into(),
        ));
    }
    let reviews = provisioning_reviews(data).ok_or_else(malformed)?;
    if reviews.iter().any(|review| review.is_empty()) {
        return Err(malformed());
    }
    Ok(ProvisioningChange {
        id,
        status,
        reviews,
    })
}

fn provisioning_retry_of(data: &Value, id: &str) -> Result<ProvisioningChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed provisioning retry row".into());
    let got_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    if got_id != id {
        return Err(AdminError::Unavailable(
            "provisioning retry id mismatch".into(),
        ));
    }
    let status = req_text(data, "status", 16).ok_or_else(malformed)?;
    if status != "queued" {
        return Err(AdminError::Unavailable(
            "provisioning retry status mismatch".into(),
        ));
    }
    Ok(ProvisioningChange {
        id: got_id,
        status,
        reviews: Vec::new(),
    })
}

fn field_value_text(value: &Value) -> Option<String> {
    let rendered = match value {
        Value::Null => String::new(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => {
            if !message_text(text) {
                return None;
            }
            text.clone()
        }
        Value::Array(_) | Value::Object(_) => value.to_string(),
    };
    (rendered.chars().count() <= TECH_FIELD_VALUE_LIMIT).then_some(rendered)
}

fn field_sync_preview_of(data: &Value) -> Result<FieldSyncPreview, AdminError> {
    let malformed = || AdminError::Unavailable("malformed field sync preview".into());
    let token = digest(data, "previewToken").ok_or_else(malformed)?;
    let person_name = data
        .get("personName")
        .and_then(Value::as_str)
        .filter(|value| {
            value.chars().count() <= TECH_FIELD_NAME_LIMIT
                && !value
                    .chars()
                    .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}'))
        })
        .ok_or_else(malformed)?
        .to_owned();
    let raw_changes = data
        .get("changes")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_changes.is_empty() || raw_changes.len() > TECH_FIELD_CHANGE_LIMIT {
        return Err(malformed());
    }
    let mut changes = Vec::with_capacity(raw_changes.len());
    for row in raw_changes {
        let label = req_text(row, "label", TECH_FIELD_NAME_LIMIT).ok_or_else(malformed)?;
        let from = row
            .get("from")
            .and_then(field_value_text)
            .ok_or_else(malformed)?;
        let to = row
            .get("to")
            .and_then(field_value_text)
            .ok_or_else(malformed)?;
        changes.push(FieldSyncChange { label, from, to });
    }
    Ok(FieldSyncPreview {
        token,
        person_name,
        changes,
    })
}

fn field_sync_impact_of(data: &Value) -> Result<FieldSyncImpact, AdminError> {
    let malformed = || AdminError::Unavailable("malformed field sync impact".into());
    let impact = data.get("impact").ok_or_else(malformed)?;
    let list = |key: &str| tech_text_list(impact, key, TECH_FIELD_CHANGE_LIMIT, TECH_FIELD_VALUE_LIMIT);
    Ok(FieldSyncImpact {
        members_added: list("membersAdded").ok_or_else(malformed)?,
        members_removed: list("membersRemoved").ok_or_else(malformed)?,
        access_removed: list("accessRemoved").ok_or_else(malformed)?,
        access_pending: list("accessPending").ok_or_else(malformed)?,
        access_blocked: list("accessBlocked").ok_or_else(malformed)?,
        matching_people: list("matchingPeople").ok_or_else(malformed)?,
    })
}

fn field_sync_receipt_of(
    data: &Value,
    draft: &FieldSyncDraft,
) -> Result<FieldSyncReceipt, AdminError> {
    let malformed = || AdminError::Unavailable("malformed field sync receipt".into());
    let id = req_text(data, "id", 200).ok_or_else(malformed)?;
    match draft.direction {
        FieldSyncDirection::Read => {
            if id != draft.person_id {
                return Err(AdminError::Unavailable(
                    "field sync receipt person mismatch".into(),
                ));
            }
            let token = digest(data, "previewToken").ok_or_else(malformed)?;
            let impact = field_sync_impact_of(data)?;
            Ok(FieldSyncReceipt::Read { id, token, impact })
        }
        FieldSyncDirection::Write => {
            let status = req_text(data, "status", 32).ok_or_else(malformed)?;
            if status != "pending_review" {
                return Err(AdminError::Unavailable(
                    "field sync receipt status mismatch".into(),
                ));
            }
            let review_id = req_text(data, "reviewId", 200).ok_or_else(malformed)?;
            Ok(FieldSyncReceipt::Write {
                id,
                review_id,
                status,
            })
        }
    }
}

fn req_version(row: &Value, key: &str, min: i64) -> Option<i64> {
    row.get(key)?
        .as_i64()
        .filter(|value| *value >= min && *value <= BRAND_VERSION_LIMIT)
}

fn brand_reason(reason: &str) -> Result<String, AdminError> {
    let reason = reason.trim();
    if !(3..=BRAND_REASON_LIMIT).contains(&reason.chars().count()) {
        return Err(AdminError::Invalid(
            "Provide a Brand identity change reason.".into(),
        ));
    }
    Ok(reason.to_owned())
}

fn brand_identity_checked(identity: &BrandIdentity) -> Result<BrandIdentity, AdminError> {
    let short_name = identity.short_name.trim();
    if !(1..=40).contains(&short_name.chars().count()) {
        return Err(AdminError::Invalid(
            "Provide a Brand short name of 1 to 40 characters.".into(),
        ));
    }
    let tagline = identity.tagline.trim();
    if tagline.chars().count() > 160 {
        return Err(AdminError::Invalid(
            "Use a Brand tagline of at most 160 characters.".into(),
        ));
    }
    let accent = identity.accent_color.as_str();
    if accent.chars().count() != 7
        || !accent.starts_with('#')
        || !accent[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(AdminError::Invalid(
            "Use a six-digit hex Brand accent color such as #224488.".into(),
        ));
    }
    let logo = match &identity.logo_publication_id {
        None => None,
        Some(value) => {
            let value = value.trim();
            if !text(value, 200) {
                return Err(AdminError::Invalid(
                    "Choose an approved logo publication or none.".into(),
                ));
            }
            Some(value.to_owned())
        }
    };
    Ok(BrandIdentity {
        short_name: short_name.to_owned(),
        tagline: tagline.to_owned(),
        accent_color: accent.to_ascii_lowercase(),
        logo_publication_id: logo,
    })
}

fn brand_change_of(
    data: &Value,
    id: &str,
    want_status: &str,
    expected_version: i64,
    published: Option<i64>,
) -> Result<BrandChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed brand identity change row".into());
    let got_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    if !id.is_empty() && got_id != id {
        return Err(AdminError::Unavailable("brand change id mismatch".into()));
    }
    let status = req_text(data, "status", 16).ok_or_else(malformed)?;
    if status != want_status {
        return Err(AdminError::Unavailable(
            "brand change status mismatch".into(),
        ));
    }
    let version = req_version(data, "version", 1).ok_or_else(malformed)?;
    if version != expected_version.saturating_add(1) {
        return Err(AdminError::Unavailable(
            "brand change version mismatch".into(),
        ));
    }
    let published_id = match data.get("publishedId") {
        None => None,
        Some(_) => opt_text(data, "publishedId", 200).ok_or_else(malformed)?,
    };
    let revision = match data.get("revision") {
        None => None,
        Some(_) => Some(req_version(data, "revision", 1).ok_or_else(malformed)?),
    };
    let published_version = match data.get("publishedVersion") {
        None => None,
        Some(_) => Some(req_version(data, "publishedVersion", 1).ok_or_else(malformed)?),
    };
    match published {
        Some(expected_published) => {
            if published_id.is_none()
                || revision.is_none()
                || published_version != Some(expected_published.saturating_add(1))
            {
                return Err(malformed());
            }
        }
        None => {
            if published_id.is_some() || revision.is_some() || published_version.is_some() {
                return Err(malformed());
            }
        }
    }
    Ok(BrandChange {
        id: got_id,
        status,
        version,
        published_id,
        revision,
        published_version,
    })
}

fn brand_rollback_change_of(
    data: &Value,
    id: &str,
    expected_published: i64,
) -> Result<BrandRollbackChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed brand rollback change row".into());
    let got_id = req_text(data, "id", 200).ok_or_else(malformed)?;
    if got_id != id {
        return Err(AdminError::Unavailable("brand rollback id mismatch".into()));
    }
    let revision = req_version(data, "revision", 1).ok_or_else(malformed)?;
    let published_version = req_version(data, "publishedVersion", 1).ok_or_else(malformed)?;
    if published_version != expected_published.saturating_add(1) {
        return Err(AdminError::Unavailable(
            "brand rollback published version mismatch".into(),
        ));
    }
    Ok(BrandRollbackChange {
        id: got_id,
        revision,
        published_version,
    })
}

fn brand_lock_change_of(
    data: &Value,
    category: BrandCategory,
    locked: bool,
    expected_version: i64,
) -> Result<BrandLockChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed brand category lock change row".into());
    let got_category = req_text(data, "category", 16)
        .and_then(|value| BrandCategory::parse(&value))
        .ok_or_else(malformed)?;
    if got_category != category {
        return Err(AdminError::Unavailable(
            "brand category lock category mismatch".into(),
        ));
    }
    let got_locked = data.get("locked").and_then(Value::as_bool).ok_or_else(malformed)?;
    if got_locked != locked {
        return Err(AdminError::Unavailable(
            "brand category lock state mismatch".into(),
        ));
    }
    let version = req_version(data, "version", 1).ok_or_else(malformed)?;
    if version != expected_version.saturating_add(1) {
        return Err(AdminError::Unavailable(
            "brand category lock version mismatch".into(),
        ));
    }
    Ok(BrandLockChange {
        category: got_category,
        locked: got_locked,
        version,
    })
}

fn brand_identity_of(value: &Value) -> Option<BrandIdentity> {
    let root = value.as_object()?;
    if root.len() != 2 || !root.contains_key("identity") || !root.contains_key("visual") {
        return None;
    }
    let identity = root.get("identity")?.as_object()?;
    if identity.keys().any(|key| key != "shortName" && key != "tagline") {
        return None;
    }
    let short_raw = identity.get("shortName")?.as_str()?.trim();
    if short_raw.is_empty() || !text(short_raw, 40) {
        return None;
    }
    let tagline = match identity.get("tagline") {
        None => String::new(),
        Some(value) => {
            let tagline = value.as_str()?.trim();
            if tagline.chars().count() > 160
                || tagline
                    .chars()
                    .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}'))
            {
                return None;
            }
            tagline.to_owned()
        }
    };
    let visual = root.get("visual")?.as_object()?;
    if visual
        .keys()
        .any(|key| key != "accentColor" && key != "logoPublicationId")
    {
        return None;
    }
    let accent = visual.get("accentColor")?.as_str()?;
    if accent.chars().count() != 7
        || !accent.starts_with('#')
        || !accent[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }
    let logo = match visual.get("logoPublicationId")? {
        Value::Null => None,
        Value::String(value) if text(value, 200) => Some(value.clone()),
        _ => return None,
    };
    Some(BrandIdentity {
        short_name: short_raw.to_owned(),
        tagline,
        accent_color: accent.to_ascii_lowercase(),
        logo_publication_id: logo,
    })
}

fn brand_identity_json_of(raw: &str) -> Option<BrandIdentity> {
    if raw.chars().count() > 4000 {
        return None;
    }
    let value: Value = serde_json::from_str(raw).ok()?;
    brand_identity_of(&value)
}

fn brand_draft_of(row: &Value) -> Option<BrandDraft> {
    let status = req_text(row, "status", 16)?;
    if !matches!(status.as_str(), "draft" | "published" | "cancelled") {
        return None;
    }
    Some(BrandDraft {
        id: req_text(row, "id", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        based_revision: req_version(row, "based_revision", 0)?,
        identity: brand_identity_json_of(&req_text(row, "identity_json", 4000)?)?,
        status,
        version: req_version(row, "version", 1)?,
        created_by: req_text(row, "created_by", 200)?,
        updated_by: req_text(row, "updated_by", 200)?,
        created_at: req_int(row, "created_at", 0)?,
        updated_at: req_int(row, "updated_at", 0)?,
    })
}

fn brand_version_of(row: &Value) -> Option<BrandVersion> {
    let identity = brand_identity_json_of(&req_text(row, "identity_json", 4000)?)?;
    let created_by = req_text(row, "created_by", 200)?;
    let published_by = req_text(row, "published_by", 200)?;
    if created_by == published_by {
        return None;
    }
    Some(BrandVersion {
        id: req_text(row, "id", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        revision: req_version(row, "revision", 1)?,
        identity,
        draft_id: req_text(row, "draft_id", 200)?,
        draft_version: req_version(row, "draft_version", 1)?,
        created_by,
        published_by,
        published_at: req_int(row, "published_at", 0)?,
    })
}

fn brand_active_of(row: &Value) -> Option<BrandActive> {
    let identity = brand_identity_json_of(&req_text(row, "identity_json", 4000)?)?;
    if brand_identity_of(row.get("identity")?)? != identity {
        return None;
    }
    let created_by = req_text(row, "created_by", 200)?;
    let published_by = req_text(row, "published_by", 200)?;
    if created_by == published_by {
        return None;
    }
    Some(BrandActive {
        id: req_text(row, "id", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        revision: req_version(row, "revision", 1)?,
        identity,
        draft_id: req_text(row, "draft_id", 200)?,
        draft_version: req_version(row, "draft_version", 1)?,
        created_by,
        published_by,
        published_at: req_int(row, "published_at", 0)?,
        active_version: req_version(row, "active_version", 1)?,
    })
}

fn brand_lock_of(row: &Value) -> Option<BrandLock> {
    let category = req_text(row, "category", 16).and_then(|value| BrandCategory::parse(&value))?;
    let locked = row.get("locked")?.as_bool()?;
    let snapshot = req_text(row, "approved_snapshot_json", 100_000)?;
    serde_json::from_str::<Value>(&snapshot).ok()?;
    Some(BrandLock {
        company_id: req_text(row, "company_id", 200)?,
        category,
        locked,
        version: req_version(row, "version", 1)?,
        updated_by: req_text(row, "updated_by", 200)?,
        reason: req_text(row, "reason", BRAND_REASON_LIMIT)?,
        updated_at: req_int(row, "updated_at", 0)?,
    })
}

fn brand_event_of(row: &Value) -> Option<BrandEvent> {
    let details = req_text(row, "details_json", 100_000)?;
    serde_json::from_str::<Value>(&details).ok()?;
    Some(BrandEvent {
        id: req_text(row, "id", 200)?,
        company_id: req_text(row, "company_id", 200)?,
        record_id: req_text(row, "record_id", 200)?,
        action: req_text(row, "action", 64)?,
        version: req_version(row, "version", 0)?,
        actor_id: req_text(row, "actor_id", 200)?,
        reason: req_text(row, "reason", BRAND_REASON_LIMIT)?,
        created_at: req_int(row, "created_at", 0)?,
    })
}

fn brand_media_of(row: &Value) -> Option<BrandMedia> {
    let name = match row.get("name")? {
        Value::Null => None,
        Value::String(value)
            if value.chars().count() <= 2000
                && !value
                    .chars()
                    .any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}')) =>
        {
            Some(value.clone())
        }
        _ => return None,
    };
    Some(BrandMedia {
        id: req_text(row, "id", 200)?,
        name,
    })
}

fn brand_workspace_of(
    data: &Value,
    expected: Option<&str>,
) -> Result<BrandWorkspace, AdminError> {
    let malformed = || AdminError::Unavailable("malformed brand identity workspace".into());
    let raw_drafts = data
        .get("drafts")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_versions = data
        .get("versions")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_locks = data
        .get("locks")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_history = data
        .get("history")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_media = data
        .get("media")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_drafts.len() > BRAND_LIMIT
        || raw_versions.len() > BRAND_LIMIT
        || raw_media.len() > BRAND_LIMIT
        || raw_history.len() > BRAND_HISTORY_LIMIT
    {
        return Err(malformed());
    }
    let mut drafts = Vec::with_capacity(raw_drafts.len());
    for row in raw_drafts {
        drafts.push(
            brand_draft_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed brand draft row".into()))?,
        );
    }
    let mut versions = Vec::with_capacity(raw_versions.len());
    for row in raw_versions {
        versions.push(
            brand_version_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed brand version row".into()))?,
        );
    }
    let mut locks = Vec::with_capacity(raw_locks.len());
    for row in raw_locks {
        locks.push(
            brand_lock_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed brand category lock row".into()))?,
        );
    }
    let mut history = Vec::with_capacity(raw_history.len());
    for row in raw_history {
        history.push(
            brand_event_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed brand history row".into()))?,
        );
    }
    let mut media = Vec::with_capacity(raw_media.len());
    for row in raw_media {
        media.push(
            brand_media_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed brand media row".into()))?,
        );
    }
    let active = match data.get("active").ok_or_else(malformed)? {
        Value::Null => None,
        row => Some(
            brand_active_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed brand active row".into()))?,
        ),
    };
    let mut seen = std::collections::HashSet::new();
    if !drafts.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !versions.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !history.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !media.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !locks
        .iter()
        .all(|row| seen.insert(row.category.as_str()))
    {
        return Err(malformed());
    }
    company_check(
        expected,
        drafts
            .iter()
            .map(|row| row.company_id.as_str())
            .chain(versions.iter().map(|row| row.company_id.as_str()))
            .chain(locks.iter().map(|row| row.company_id.as_str()))
            .chain(history.iter().map(|row| row.company_id.as_str()))
            .chain(active.iter().map(|row| row.company_id.as_str())),
        "company mismatch in brand identity workspace",
    )?;
    Ok(BrandWorkspace {
        drafts,
        versions,
        locks,
        history,
        active,
        initial: brand_identity_of(data.get("initial").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        media,
        actor_id: req_text(data, "actor_id", 200).ok_or_else(malformed)?,
        can_manage: data
            .get("can_manage")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?,
        can_lock: data
            .get("can_lock")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?,
    })
}

fn executive_usage_of(body: &str, company: &str, month: &str) -> Result<ExecutiveUsage, AdminError> {
    let malformed = || AdminError::Unavailable("malformed executive usage".into());
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let got_company = req_text(&root, "companyId", USAGE_COMPANY_LIMIT).ok_or_else(malformed)?;
    if got_company != company {
        return Err(AdminError::Unavailable(
            "executive usage company mismatch".into(),
        ));
    }
    let got_month = req_text(&root, "month", 7).ok_or_else(malformed)?;
    if got_month != month {
        return Err(AdminError::Unavailable(
            "executive usage month mismatch".into(),
        ));
    }
    let generation_jobs = req_int(&root, "generationJobs", 0).ok_or_else(malformed)?;
    if generation_jobs > USAGE_GENERATION_LIMIT {
        return Err(malformed());
    }
    Ok(ExecutiveUsage {
        company_id: got_company,
        month: got_month,
        generation_jobs,
    })
}

fn usage_item_of(row: &Value, month: &str) -> Option<UsageItem> {
    let kind = req_text(row, "type", 16)?;
    let unit = req_text(row, "unit", 16)?;
    if !matches!(
        (kind.as_str(), unit.as_str()),
        ("ai", "tokens") | ("storage", "bytes")
    ) {
        return None;
    }
    let period = req_text(row, "period", 7)?;
    if period != month {
        return None;
    }
    let request_status = match row.get("requestStatus") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if matches!(value.as_str(), "succeeded" | "failed") => {
            Some(value.clone())
        }
        Some(_) => return None,
    };
    Some(UsageItem {
        id: req_text(row, "id", USAGE_ID_LIMIT)?,
        holding_id: req_text(row, "holdingId", 200)?,
        company_id: req_text(row, "companyId", 200)?,
        company_name: req_text(row, "companyName", USAGE_NAME_LIMIT)?,
        branch_id: opt_text(row, "branchId", 200)?,
        branch_name: opt_text(row, "branchName", USAGE_NAME_LIMIT)?,
        kind,
        quantity: req_int(row, "quantity", 0)?,
        unit,
        period,
        source: req_text(row, "source", 1000)?,
        pricing_status: req_text(row, "pricingStatus", 40)?,
        funding_source: req_text(row, "fundingSource", 40)?,
        input_tokens: req_int(row, "inputTokens", 0)?,
        output_tokens: req_int(row, "outputTokens", 0)?,
        average_daily_bytes: req_int(row, "averageDailyBytes", 0)?,
        request_status,
        gateway_status: opt_text(row, "gatewayStatus", 40)?,
        provider: opt_text(row, "provider", 200)?,
        cost_status: req_text(row, "costStatus", 40)?,
        verified_cost_satang: opt_int(row, "verifiedCostSatang")?,
        cost_evidence_key: opt_text(row, "costEvidenceKey", 200)?,
        cost_reconciled_at: opt_int(row, "costReconciledAt")?,
    })
}

fn usage_report_of(data: &Value, month: &str) -> Result<UsageReport, AdminError> {
    let malformed = || AdminError::Unavailable("malformed usage report".into());
    if data.get("scope").and_then(Value::as_str) != Some("platform") {
        return Err(malformed());
    }
    let got_month = req_text(data, "month", 7).ok_or_else(malformed)?;
    if got_month != month {
        return Err(AdminError::Unavailable("usage report month mismatch".into()));
    }
    let raw_items = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_holdings = data
        .get("holdings")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_items.len() > USAGE_ITEM_LIMIT || raw_holdings.len() > USAGE_HOLDING_LIMIT {
        return Err(malformed());
    }
    let mut items = Vec::with_capacity(raw_items.len());
    for row in raw_items {
        items.push(
            usage_item_of(row, month)
                .ok_or_else(|| AdminError::Unavailable("malformed usage item row".into()))?,
        );
    }
    let mut groups = Vec::new();
    for holding in raw_holdings {
        let holding_id = req_text(holding, "holdingId", 200).ok_or_else(malformed)?;
        let holding_name =
            req_text(holding, "holdingName", USAGE_NAME_LIMIT).ok_or_else(malformed)?;
        groups.push(UsageGroup {
            id: holding_id.clone(),
            name: holding_name,
            period: got_month.clone(),
            holding_id: holding_id.clone(),
            company_id: None,
            branch_id: None,
            unassigned: false,
        });
        let companies = holding
            .get("companies")
            .and_then(Value::as_array)
            .ok_or_else(malformed)?;
        if companies.len() > USAGE_HOLDING_LIMIT {
            return Err(malformed());
        }
        for company in companies {
            let company_id = req_text(company, "companyId", 200).ok_or_else(malformed)?;
            let company_name =
                req_text(company, "companyName", USAGE_NAME_LIMIT).ok_or_else(malformed)?;
            groups.push(UsageGroup {
                id: company_id.clone(),
                name: company_name,
                period: got_month.clone(),
                holding_id: holding_id.clone(),
                company_id: Some(company_id.clone()),
                branch_id: None,
                unassigned: false,
            });
            groups.push(UsageGroup {
                id: format!("{company_id}:unassigned"),
                name: "Company-wide / unassigned Branch".into(),
                period: got_month.clone(),
                holding_id: holding_id.clone(),
                company_id: Some(company_id.clone()),
                branch_id: None,
                unassigned: true,
            });
            let branches = company
                .get("branches")
                .and_then(Value::as_array)
                .ok_or_else(malformed)?;
            if branches.len() > USAGE_HOLDING_LIMIT {
                return Err(malformed());
            }
            for branch in branches {
                let branch_id = req_text(branch, "branchId", 200).ok_or_else(malformed)?;
                let branch_name =
                    req_text(branch, "branchName", USAGE_NAME_LIMIT).ok_or_else(malformed)?;
                groups.push(UsageGroup {
                    id: branch_id.clone(),
                    name: branch_name,
                    period: got_month.clone(),
                    holding_id: holding_id.clone(),
                    company_id: Some(company_id.clone()),
                    branch_id: Some(branch_id),
                    unassigned: false,
                });
            }
        }
    }
    Ok(UsageReport { items, groups })
}

fn usage_item_in(report: &UsageReport, id: &str) -> Result<Option<UsageItem>, AdminError> {
    let mut found: Option<UsageItem> = None;
    for item in &report.items {
        if item.id == id {
            if found.is_some() {
                return Err(AdminError::Unavailable("duplicate usage item record".into()));
            }
            found = Some(item.clone());
        }
    }
    Ok(found)
}

fn usage_group_in(report: &UsageReport, id: &str) -> Result<Option<UsageGroup>, AdminError> {
    let mut found: Option<UsageGroup> = None;
    for group in &report.groups {
        if group.id == id {
            if found.is_some() {
                return Err(AdminError::Unavailable("duplicate usage group record".into()));
            }
            found = Some(group.clone());
        }
    }
    Ok(found)
}

fn billing_multiline_text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && !value.chars().any(|character| {
            character.is_control() && !matches!(character, '\n' | '\r' | '\t')
        })
}

fn req_multiline_text(row: &Value, key: &str, max: usize) -> Option<String> {
    let value = row.get(key)?.as_str()?;
    billing_multiline_text(value, max).then(|| value.to_owned())
}

fn billing_reason_checked(reason: &str) -> Result<String, AdminError> {
    let reason = reason.trim();
    if !(3..=BILLING_REASON_LIMIT).contains(&reason.chars().count())
        || reason
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        return Err(AdminError::Invalid(
            "Provide a Billing change reason.".into(),
        ));
    }
    Ok(reason.to_owned())
}

fn billing_draft_checked(draft: &BillingCostDraft) -> Result<BillingCostDraft, AdminError> {
    if !text(&draft.period_id, 200) {
        return Err(AdminError::Invalid("billing period id is required".into()));
    }
    if draft
        .cost_id
        .as_deref()
        .is_some_and(|value| !text(value, 200))
    {
        return Err(AdminError::Invalid("billing cost id is invalid".into()));
    }
    if !matches!(
        draft.category.as_str(),
        "hosting" | "storage" | "provider_ai" | "adjustment"
    ) {
        return Err(AdminError::Invalid("Choose a Billing cost category.".into()));
    }
    if !(-100_000_000..=100_000_000).contains(&draft.amount_satang) {
        return Err(AdminError::Invalid("Enter a Billing amount in satang.".into()));
    }
    if draft.category != "adjustment" && draft.amount_satang < 0 {
        return Err(AdminError::Invalid("Only adjustments may be negative.".into()));
    }
    if draft.service_start < 0 || draft.service_end <= draft.service_start {
        return Err(AdminError::Invalid(
            "Service dates must be inside the original service period.".into(),
        ));
    }
    let note = draft.note.trim();
    if !billing_multiline_text(note, 2000) {
        return Err(AdminError::Invalid("Provide a Billing cost note.".into()));
    }
    if draft
        .evidence_id
        .as_deref()
        .is_some_and(|value| !text(value, 200))
    {
        return Err(AdminError::Invalid("billing evidence id is invalid".into()));
    }
    if draft
        .original_invoice_id
        .as_deref()
        .is_some_and(|value| !text(value, 200))
    {
        return Err(AdminError::Invalid("billing original invoice id is invalid".into()));
    }
    if draft.category == "adjustment" && draft.original_invoice_id.is_none() {
        return Err(AdminError::Invalid(
            "An adjustment must reference the original invoice.".into(),
        ));
    }
    if !draft.simulated && draft.evidence_id.is_none() {
        return Err(AdminError::Invalid(
            "Attach private evidence for an actual provider cost, or explicitly label a simulated fixture.".into(),
        ));
    }
    Ok(BillingCostDraft {
        period_id: draft.period_id.clone(),
        cost_id: draft.cost_id.clone(),
        category: draft.category.clone(),
        amount_satang: draft.amount_satang,
        service_start: draft.service_start,
        service_end: draft.service_end,
        note: note.to_owned(),
        simulated: draft.simulated,
        evidence_id: draft.evidence_id.clone(),
        original_invoice_id: draft.original_invoice_id.clone(),
    })
}

fn billing_change_of(data: &Value) -> Result<BillingChange, AdminError> {
    let malformed = || AdminError::Unavailable("malformed billing change row".into());
    let object = data.as_object().ok_or_else(malformed)?;
    if object.len() != 1 || object.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(malformed());
    }
    Ok(BillingChange { ok: true })
}

fn billing_plan_id(value: &str) -> bool {
    matches!(
        value,
        "infrastructure" | "standard" | "priority" | "platform_usage"
    )
}

fn billing_month(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    chars.len() == 7
        && chars[4] == '-'
        && chars[..4].iter().all(|character| character.is_ascii_digit())
        && matches!(
            &chars[5..],
            ['0', '1']
                | ['0', '2']
                | ['0', '3']
                | ['0', '4']
                | ['0', '5']
                | ['0', '6']
                | ['0', '7']
                | ['0', '8']
                | ['0', '9']
                | ['1', '0']
                | ['1', '1']
                | ['1', '2']
        )
}

fn billing_account_of(row: &Value) -> Option<BillingAccount> {
    let payment_mode = req_text(row, "payment_mode", 7)?;
    if !matches!(payment_mode.as_str(), "manual" | "auto") {
        return None;
    }
    let card_present = match row.get("card_json")? {
        Value::Null => false,
        Value::String(value) => {
            if value.chars().count() > 16 * 1024 {
                return None;
            }
            !value.is_empty()
        }
        _ => return None,
    };
    let setup_state = opt_text(row, "setup_state", 80)?;
    if setup_state.as_deref().is_some_and(|value| value.is_empty()) {
        return None;
    }
    Some(BillingAccount {
        holding_id: req_text(row, "holding_id", 200)?,
        version: req_int(row, "version", 0)?,
        customer_id: opt_text(row, "customer_id", 200)?,
        payment_mode,
        consent_at: opt_int(row, "consent_at")?,
        setup_state,
        card_present,
    })
}

fn billing_enrollment_of(row: &Value) -> Option<BillingEnrollment> {
    let plan_id = req_text(row, "plan_id", 32)?;
    if !billing_plan_id(&plan_id) {
        return None;
    }
    let pending_plan = opt_text(row, "pending_plan", 32)?;
    if pending_plan
        .as_deref()
        .is_some_and(|value| !billing_plan_id(value))
    {
        return None;
    }
    Some(BillingEnrollment {
        id: req_text(row, "id", 200)?,
        plan_id,
        started_at: req_int(row, "started_at", 0)?,
        ended_at: opt_int(row, "ended_at")?,
        pending_plan,
        pending_end: row.get("pending_end")?.as_bool()?,
        effective_at: opt_int(row, "effective_at")?,
    })
}

fn billing_plan_of(row: &Value) -> Option<BillingPlan> {
    let id = req_text(row, "id", 32)?;
    if !billing_plan_id(&id) {
        return None;
    }
    let support = req_int(row, "support_satang", 0)?;
    if support > 100_000_000 {
        return None;
    }
    let effective_month = req_text(row, "effective_month", 7)?;
    if !billing_month(&effective_month) {
        return None;
    }
    Some(BillingPlan {
        id,
        revision: req_int(row, "revision", 1)?,
        name: req_text(row, "name", 160)?,
        support_satang: support,
        effective_month,
    })
}

fn billing_period_of(row: &Value) -> Option<BillingPeriod> {
    let month = req_text(row, "month", 7)?;
    if !billing_month(&month) {
        return None;
    }
    let plan_id = req_text(row, "plan_id", 32)?;
    if !billing_plan_id(&plan_id) {
        return None;
    }
    let start_at = req_int(row, "start_at", 0)?;
    let end_at = req_int(row, "end_at", 0)?;
    if end_at <= start_at {
        return None;
    }
    Some(BillingPeriod {
        id: req_text(row, "id", 200)?,
        month,
        start_at,
        end_at,
        plan_id,
        plan_revision: req_int(row, "plan_revision", 1)?,
        support_satang: req_int(row, "support_satang", 0)?,
        costs_complete: row.get("costs_complete")?.as_bool()?,
        closed_at: opt_int(row, "closed_at")?,
    })
}

fn billing_cost_of(row: &Value) -> Option<BillingCost> {
    let category = req_text(row, "category", 16)?;
    if !matches!(category.as_str(), "hosting" | "storage" | "provider_ai" | "adjustment") {
        return None;
    }
    let amount = row.get("amount_satang")?.as_i64()?;
    if !(-100_000_000..=100_000_000).contains(&amount)
        || (category != "adjustment" && amount < 0)
    {
        return None;
    }
    let note = req_multiline_text(row, "note", 2000)?;
    let service_start = req_int(row, "service_start", 0)?;
    let service_end = req_int(row, "service_end", 0)?;
    if service_end <= service_start {
        return None;
    }
    Some(BillingCost {
        id: req_text(row, "id", 200)?,
        period_id: req_text(row, "period_id", 200)?,
        category,
        amount_satang: amount,
        service_start,
        service_end,
        note,
        simulated: row.get("simulated")?.as_bool()?,
        evidence_id: opt_text(row, "evidence_id", 200)?,
        invoice_id: opt_text(row, "invoice_id", 200)?,
        original_invoice_id: opt_text(row, "original_invoice_id", 200)?,
    })
}

fn billing_invoice_of(row: &Value) -> Option<BillingInvoice> {
    let kind = req_text(row, "kind", 16)?;
    if !matches!(kind.as_str(), "main" | "adjustment") {
        return None;
    }
    let lines_raw = req_text(row, "lines_json", 4096 * 1024)?;
    let lines: Value = serde_json::from_str(&lines_raw).ok()?;
    let line_count = lines.as_array()?.len();
    if line_count > 4096 {
        return None;
    }
    let hosted_url = opt_text(row, "hosted_url", 2048)?;
    let pdf_url = opt_text(row, "pdf_url", 2048)?;
    Some(BillingInvoice {
        id: req_text(row, "id", 200)?,
        period_id: req_text(row, "period_id", 200)?,
        kind,
        status: req_text(row, "status", 40)?,
        total_satang: req_int(row, "total_satang", 0)?,
        line_count: line_count as i64,
        stripe_id: opt_text(row, "stripe_id", 200)?,
        has_hosted_url: hosted_url.is_some_and(|value| !value.is_empty()),
        has_pdf_url: pdf_url.is_some_and(|value| !value.is_empty()),
        due_at: opt_int(row, "due_at")?,
        payment_state: opt_text(row, "payment_state", 80)?,
        created_at: req_int(row, "created_at", 0)?,
        original_invoice_id: opt_text(row, "original_invoice_id", 200)?,
    })
}

fn billing_line_of(row: &Value, invoice_id: &str, index: usize) -> Option<BillingLine> {
    let amount = row.get("amount")?.as_i64()?;
    if !(-100_000_000..=100_000_000).contains(&amount) {
        return None;
    }
    let service_start = req_int(row, "start", 0)?;
    let service_end = req_int(row, "end", 0)?;
    if service_end <= service_start {
        return None;
    }
    let cost_id = match row.get("costId") {
        None => None,
        _ => opt_text(row, "costId", 200)?,
    };
    let simulated = match row.get("simulated") {
        None => false,
        Some(value) => value.as_bool()?,
    };
    let description = req_multiline_text(row, "description", 2048)?;
    Some(BillingLine {
        id: format!("{invoice_id}:{index}"),
        invoice_id: invoice_id.to_owned(),
        description,
        amount_satang: amount,
        service_start,
        service_end,
        cost_id,
        simulated,
    })
}

fn billing_line_in(data: &Value, id: &str) -> Result<Option<BillingLine>, AdminError> {
    let malformed = || AdminError::Unavailable("malformed billing line row".into());
    let raw_invoices = data
        .get("invoices")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    for row in raw_invoices {
        let invoice_id = req_text(row, "id", 200).ok_or_else(malformed)?;
        if !id.starts_with(invoice_id.as_str()) {
            continue;
        }
        let lines_raw = req_text(row, "lines_json", 4096 * 1024).ok_or_else(malformed)?;
        let lines: Value = serde_json::from_str(&lines_raw).map_err(|_| malformed())?;
        let lines = lines.as_array().ok_or_else(malformed)?;
        if lines.len() > 4096 {
            return Err(malformed());
        }
        for (index, line) in lines.iter().enumerate() {
            let parsed =
                billing_line_of(line, &invoice_id, index).ok_or_else(malformed)?;
            if parsed.id == id {
                return Ok(Some(parsed));
            }
        }
    }
    Ok(None)
}

fn opt_sat(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Number(value)) => value
            .as_i64()
            .filter(|amount| (-100_000_000..=100_000_000).contains(amount))
            .map(Some),
        Some(_) => None,
    }
}

fn billing_ai_source_of(row: &Value) -> Option<BillingSource> {
    Some(BillingSource {
        id: req_text(row, "sourceKey", 500)?,
        kind: None,
        description: None,
        provider: opt_text(row, "provider", 200)?,
        funding_source: Some(req_text(row, "fundingSource", 80)?),
        request_status: opt_text(row, "requestStatus", 200)?,
        gateway_status: opt_text(row, "gatewayStatus", 200)?,
        measured_quantity: None,
        amount_satang: None,
        verified_provider_cost_satang: opt_sat(row, "verifiedProviderCostSatang")?,
        reconciliation_status: None,
        statement_id: None,
        evidence_id: None,
    })
}

fn billing_source_of(row: &Value) -> Option<BillingSource> {
    let kind = req_text(row, "kind", 16)?;
    if !matches!(kind.as_str(), "base" | "storage" | "ai" | "seat" | "extra") {
        return None;
    }
    let status = req_text(row, "reconciliationStatus", 16)?;
    if !matches!(status.as_str(), "verified" | "missing" | "not_required") {
        return None;
    }
    Some(BillingSource {
        id: req_text(row, "sourceKey", 500)?,
        kind: Some(kind),
        description: Some(req_multiline_text(row, "description", 2048)?),
        provider: opt_text(row, "provider", 200)?,
        funding_source: opt_text(row, "fundingSource", 80)?,
        request_status: opt_text(row, "requestStatus", 200)?,
        gateway_status: None,
        measured_quantity: opt_text(row, "measuredQuantity", 200)?,
        amount_satang: opt_sat(row, "amountSatang")?,
        verified_provider_cost_satang: opt_sat(row, "verifiedProviderCostSatang")?,
        reconciliation_status: Some(status),
        statement_id: opt_text(row, "statementId", 200)?,
        evidence_id: opt_text(row, "evidenceId", 200)?,
    })
}

fn billing_source_in(data: &Value, id: &str, holding_id: &str) -> Result<Option<BillingSource>, AdminError> {
    let malformed = || AdminError::Unavailable("malformed billing source row".into());
    let holding = req_text(data, "holdingId", 200).ok_or_else(malformed)?;
    if holding != holding_id {
        return Err(AdminError::Unavailable(
            "billing source holding mismatch".into(),
        ));
    }
    if let Some(sources) = data
        .get("measuredEvidence")
        .and_then(|evidence| evidence.get("ai"))
        .and_then(|ai| ai.get("sources"))
    {
        let sources = sources.as_array().ok_or_else(malformed)?;
        if sources.len() > 4096 {
            return Err(malformed());
        }
        for row in sources {
            let parsed = billing_ai_source_of(row).ok_or_else(malformed)?;
            if parsed.id == id {
                return Ok(Some(parsed));
            }
        }
    }
    let sources = data
        .get("sources")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if sources.len() > 4096 {
        return Err(malformed());
    }
    for row in sources {
        let parsed = billing_source_of(row).ok_or_else(malformed)?;
        if parsed.id == id {
            return Ok(Some(parsed));
        }
    }
    Ok(None)
}

fn billing_audit_of(row: &Value) -> Option<BillingAudit> {
    let reason = req_multiline_text(row, "reason", BILLING_REASON_LIMIT)?;
    Some(BillingAudit {
        id: req_text(row, "id", 200)?,
        actor: req_text(row, "actor", 200)?,
        action: req_text(row, "action", 80)?,
        reason,
        created_at: req_int(row, "created_at", 0)?,
    })
}

fn billing_job_of(row: &Value) -> Option<BillingJob> {
    Some(BillingJob {
        id: req_text(row, "id", 200)?,
        state: req_text(row, "state", 40)?,
        last_error: opt_text(row, "last_error", 4000)?,
    })
}

fn billing_legacy_of(row: &Value) -> Option<BillingLegacy> {
    Some(BillingLegacy {
        status: req_text(row, "status", 80)?,
        subscription_id: opt_text(row, "subscription_id", 200)?,
    })
}

fn billing_workspace_of(
    data: &Value,
    can_manage: bool,
    holding_id: &str,
) -> Result<BillingWorkspace, AdminError> {
    let malformed = || AdminError::Unavailable("malformed billing workspace".into());
    if data.get("sandbox").and_then(Value::as_bool) != Some(true) {
        return Err(malformed());
    }
    let raw_plans = data
        .get("plans")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_periods = data
        .get("periods")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_costs = data
        .get("costs")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_invoices = data
        .get("invoices")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_audit = data
        .get("audit")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_jobs = data
        .get("jobs")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_plans.len() > BILLING_LIMIT
        || raw_periods.len() > BILLING_LIMIT
        || raw_costs.len() > BILLING_LIMIT
        || raw_invoices.len() > BILLING_LIMIT
        || raw_jobs.len() > BILLING_LIMIT
        || raw_audit.len() > BILLING_AUDIT_LIMIT
    {
        return Err(malformed());
    }
    let account = match data.get("account").ok_or_else(malformed)? {
        Value::Null => None,
        row => Some(
            billing_account_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed billing account row".into()))?,
        ),
    };
    if account
        .as_ref()
        .is_some_and(|row| row.holding_id != holding_id)
    {
        return Err(AdminError::Unavailable(
            "billing workspace holding mismatch".into(),
        ));
    }
    let enrollment = match data.get("enrollment").ok_or_else(malformed)? {
        Value::Null => None,
        row => Some(
            billing_enrollment_of(row).ok_or_else(|| {
                AdminError::Unavailable("malformed billing enrollment row".into())
            })?,
        ),
    };
    let legacy = match data.get("legacy").ok_or_else(malformed)? {
        Value::Null => None,
        row => Some(
            billing_legacy_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed billing legacy row".into()))?,
        ),
    };
    let mut plans = Vec::with_capacity(raw_plans.len());
    for row in raw_plans {
        plans.push(
            billing_plan_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed billing plan row".into()))?,
        );
    }
    let mut periods = Vec::with_capacity(raw_periods.len());
    for row in raw_periods {
        periods.push(
            billing_period_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed billing period row".into()))?,
        );
    }
    let mut costs = Vec::with_capacity(raw_costs.len());
    for row in raw_costs {
        costs.push(
            billing_cost_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed billing cost row".into()))?,
        );
    }
    let mut invoices = Vec::with_capacity(raw_invoices.len());
    for row in raw_invoices {
        invoices.push(
            billing_invoice_of(row).ok_or_else(|| {
                AdminError::Unavailable("malformed billing invoice row".into())
            })?,
        );
    }
    let mut audit = Vec::with_capacity(raw_audit.len());
    for row in raw_audit {
        audit.push(
            billing_audit_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed billing audit row".into()))?,
        );
    }
    let mut jobs = Vec::with_capacity(raw_jobs.len());
    for row in raw_jobs {
        jobs.push(
            billing_job_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed billing job row".into()))?,
        );
    }
    let mut seen = std::collections::HashSet::new();
    if !periods.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !costs.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !invoices.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !audit.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    seen.clear();
    if !jobs.iter().all(|row| seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    if !costs
        .iter()
        .all(|cost| periods.iter().any(|period| period.id == cost.period_id))
        || !invoices
            .iter()
            .all(|invoice| periods.iter().any(|period| period.id == invoice.period_id))
    {
        return Err(malformed());
    }
    Ok(BillingWorkspace {
        now: req_int(data, "now", 0).ok_or_else(malformed)?,
        account,
        enrollment,
        plans,
        periods,
        costs,
        invoices,
        audit,
        jobs,
        legacy,
        can_manage,
    })
}

pub fn ops_holding_id_ok(value: &str) -> bool {
    (3..=OPS_HOLDING_ID_LIMIT).contains(&value.chars().count())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

pub fn ops_slug_ok(value: &str) -> bool {
    (3..=OPS_SLUG_LIMIT).contains(&value.chars().count())
        && value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn ops_reason_checked(reason: &str, minimum: usize, message: &str) -> Result<String, AdminError> {
    let trimmed = reason.trim();
    if trimmed.chars().count() < minimum
        || reason.chars().count() > OPS_REASON_LIMIT
        || trimmed.chars().any(char::is_control)
    {
        return Err(AdminError::Invalid(message.into()));
    }
    Ok(trimmed.to_owned())
}

fn provision_holding_checked(
    draft: &ProvisionHoldingDraft,
) -> Result<ProvisionHoldingDraft, AdminError> {
    if !ops_holding_id_ok(&draft.holding_id) {
        return Err(AdminError::Invalid(
            "Choose a configured Holding resource slot.".into(),
        ));
    }
    if !ops_slug_ok(&draft.slug) {
        return Err(AdminError::Invalid(
            "Use a lowercase company URL slug with 3-40 characters.".into(),
        ));
    }
    let display_name = draft.display_name.trim();
    if !(2..=OPS_DISPLAY_LIMIT).contains(&display_name.chars().count())
        || display_name.chars().any(char::is_control)
    {
        return Err(AdminError::Invalid(
            "Enter a Holding display name between 2 and 120 characters.".into(),
        ));
    }
    if !text(&draft.write_binding, 200)
        || !text(&draft.read_binding, 200)
        || !text(&draft.files_binding, 200)
    {
        return Err(AdminError::Invalid(
            "The selected resource slot is invalid.".into(),
        ));
    }
    let reason = ops_reason_checked(
        &draft.reason,
        10,
        "Explain why this Holding should be activated.",
    )?;
    Ok(ProvisionHoldingDraft {
        holding_id: draft.holding_id.clone(),
        slug: draft.slug.clone(),
        display_name: display_name.to_owned(),
        write_binding: draft.write_binding.clone(),
        read_binding: draft.read_binding.clone(),
        files_binding: draft.files_binding.clone(),
        reason,
    })
}

fn recover_dead_letter_checked(
    draft: &RecoverDeadLetterDraft,
) -> Result<RecoverDeadLetterDraft, AdminError> {
    if !ops_holding_id_ok(&draft.holding_id) {
        return Err(AdminError::Invalid(
            "Choose a valid Holding for this failed job.".into(),
        ));
    }
    let event_ok = (2..=OPS_EVENT_LIMIT).contains(&draft.event_id.chars().count())
        && draft
            .event_id
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && draft.event_id.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'.' | b'_' | b':' | b'-')
        });
    if !event_ok {
        return Err(AdminError::Invalid("Choose a valid failed job.".into()));
    }
    if draft.expected_attempts < 1 {
        return Err(AdminError::Invalid(
            "The failed job attempt count is invalid.".into(),
        ));
    }
    if draft
        .expected_last_error
        .as_ref()
        .is_some_and(|error| error.chars().count() > OPS_ERROR_LIMIT)
    {
        return Err(AdminError::Invalid(
            "The failed job error is invalid.".into(),
        ));
    }
    let reason = ops_reason_checked(&draft.reason, 3, "Explain why this action is safe.")?;
    Ok(RecoverDeadLetterDraft {
        holding_id: draft.holding_id.clone(),
        event_id: draft.event_id.clone(),
        expected_attempts: draft.expected_attempts,
        expected_last_error: draft.expected_last_error.clone(),
        reason,
    })
}

fn run_migration_checked(draft: &RunMigrationDraft) -> Result<RunMigrationDraft, AdminError> {
    if !ops_holding_id_ok(&draft.holding_id) {
        return Err(AdminError::Invalid(
            "Choose a valid Holding for this migration run.".into(),
        ));
    }
    let reason = ops_reason_checked(&draft.reason, 3, "Explain why this action is safe.")?;
    Ok(RunMigrationDraft {
        holding_id: draft.holding_id.clone(),
        reason,
    })
}

fn ops_slot_of(row: &Value) -> Option<PlatformSlot> {
    Some(PlatformSlot {
        id: req_text(row, "id", 200)?,
        write_binding: req_text(row, "write", 200)?,
        read_binding: req_text(row, "read", 200)?,
        files_binding: req_text(row, "files", 200)?,
        beta: row.get("beta")?.as_bool()?,
        internal: row.get("internal")?.as_bool()?,
    })
}

fn ops_provision_row_of(row: &Value) -> Option<PlatformProvisionRow> {
    let status = req_text(row, "status", 32)?;
    if !matches!(status.as_str(), "provisioning" | "active") {
        return None;
    }
    Some(PlatformProvisionRow {
        id: req_text(row, "id", 200)?,
        holding_id: req_text(row, "holdingId", 200)?,
        slug: req_text(row, "slug", OPS_SLUG_LIMIT)?,
        display_name: req_text(row, "displayName", OPS_DISPLAY_LIMIT)?,
        status,
        version: req_int(row, "version", 0)?,
        error: opt_text(row, "error", 1000)?,
    })
}

fn ops_dead_letter_of(row: &Value) -> Option<PlatformDeadLetterRow> {
    Some(PlatformDeadLetterRow {
        id: req_text(row, "id", OPS_EVENT_LIMIT)?,
        event_type: req_text(row, "eventType", 200)?,
        aggregate_id: req_text(row, "aggregateId", 200)?,
        aggregate_version: req_int(row, "aggregateVersion", 0)?,
        attempts: req_int(row, "attempts", 0)?,
        last_error: opt_text(row, "lastError", OPS_ERROR_LIMIT)?,
    })
}

fn ops_control_health_of(row: &Value) -> Option<ControlHealthRow> {
    Some(ControlHealthRow {
        service: req_text(row, "service", 120)?,
        heartbeat_at: req_int(row, "heartbeatAt", 0)?,
        details: req_text(row, "details", 2000)?,
    })
}

fn ops_holding_of(row: &Value) -> Option<PlatformHoldingOp> {
    let status = req_text(row, "status", 32)?;
    if !matches!(
        status.as_str(),
        "healthy" | "pending" | "attention" | "unavailable"
    ) {
        return None;
    }
    let raw_dead = row.get("deadLetters")?.as_array()?;
    if raw_dead.len() > OPS_DEAD_LIMIT {
        return None;
    }
    let mut dead_letters = Vec::with_capacity(raw_dead.len());
    for item in raw_dead {
        dead_letters.push(ops_dead_letter_of(item)?);
    }
    let migrations = row.get("migrations")?;
    let raw_pending = migrations.get("pending")?.as_array()?;
    if raw_pending.len() > OPS_PENDING_LIMIT {
        return None;
    }
    let mut pending = Vec::with_capacity(raw_pending.len());
    for item in raw_pending {
        pending.push(
            item.as_str()
                .filter(|value| text(value, 200))
                .map(|value| value.to_owned())?,
        );
    }
    let track = req_text(migrations, "track", 200)?;
    if track != MIGRATION_TRACK {
        return None;
    }
    Some(PlatformHoldingOp {
        id: req_text(row, "id", 200)?,
        slug: req_text(row, "slug", OPS_SLUG_LIMIT)?,
        display_name: req_text(row, "displayName", OPS_DISPLAY_LIMIT)?,
        status,
        pending_events: req_int(row, "pendingEvents", 0)?,
        dead_letter_events: req_int(row, "deadLetterEvents", 0)?,
        claimed_events: req_int(row, "claimedEvents", 0)?,
        oldest_pending_at: opt_int(row, "oldestPendingAt")?,
        job_heartbeat_at: opt_int(row, "jobHeartbeatAt")?,
        error: opt_text(row, "error", 1000)?,
        dead_letters,
        migration_track: track,
        migration_applied: req_int(migrations, "applied", 0)?,
        migration_pending: pending,
        migration_latest: opt_text(migrations, "latestApplied", 200)?,
        migration_error: opt_text(migrations, "error", 1000)?,
    })
}

fn operations_workspace_of(data: &Value) -> Result<OperationsWorkspace, AdminError> {
    let malformed = || AdminError::Unavailable("malformed platform operations workspace".into());
    let provisioning = data.get("provisioning").ok_or_else(malformed)?;
    let operations = data.get("operations").ok_or_else(malformed)?;
    let raw_rows = provisioning
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_slots = provisioning
        .get("availableSlots")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_holdings = operations
        .get("holdings")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_health = operations
        .get("controlHealth")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_rows.len() > OPS_ROW_LIMIT
        || raw_slots.len() > OPS_SLOT_LIMIT
        || raw_holdings.len() > OPS_HOLDING_LIMIT
        || raw_health.len() > OPS_HEALTH_LIMIT
    {
        return Err(malformed());
    }
    let mut control_health = Vec::with_capacity(raw_health.len());
    for row in raw_health {
        control_health.push(
            ops_control_health_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed control health row".into()))?,
        );
    }
    let mut seen_health = std::collections::HashSet::new();
    if !control_health
        .iter()
        .all(|row| seen_health.insert(row.service.as_str()))
    {
        return Err(malformed());
    }
    let mut provision_rows = Vec::with_capacity(raw_rows.len());
    for row in raw_rows {
        provision_rows.push(
            ops_provision_row_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed provisioning row".into()))?,
        );
    }
    let mut slots = Vec::with_capacity(raw_slots.len());
    for row in raw_slots {
        slots.push(
            ops_slot_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed resource slot row".into()))?,
        );
    }
    let mut holdings = Vec::with_capacity(raw_holdings.len());
    for row in raw_holdings {
        holdings.push(
            ops_holding_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed holding operation row".into()))?,
        );
    }
    let mut seen = std::collections::HashSet::new();
    if !provision_rows
        .iter()
        .all(|row| seen.insert(row.id.as_str()))
        || !slots.iter().all(|row| seen.insert(row.id.as_str()))
        || !holdings.iter().all(|row| seen.insert(row.id.as_str()))
    {
        return Err(malformed());
    }
    let totals = operations.get("totals").ok_or_else(malformed)?;
    let total_holdings = req_int(totals, "holdings", 0).ok_or_else(malformed)?;
    if total_holdings != holdings.len() as i64 {
        return Err(malformed());
    }
    Ok(OperationsWorkspace {
        actor_role: req_text(operations, "actorRole", 32).ok_or_else(malformed)?,
        generated_at: req_int(operations, "generatedAt", 0).ok_or_else(malformed)?,
        control_health,
        provision_rows,
        slots,
        holdings,
        total_holdings,
        total_pending: req_int(totals, "pendingEvents", 0).ok_or_else(malformed)?,
        total_dead: req_int(totals, "deadLetterEvents", 0).ok_or_else(malformed)?,
        total_claimed: req_int(totals, "claimedEvents", 0).ok_or_else(malformed)?,
    })
}

fn provision_holding_result_of(
    data: &Value,
    checked: &ProvisionHoldingDraft,
) -> Result<ProvisionHoldingResult, AdminError> {
    let malformed = || AdminError::Unavailable("malformed provisioning result".into());
    let status = req_text(data, "status", 32).ok_or_else(malformed)?;
    if status != "active" {
        return Err(AdminError::Unavailable(
            "provisioning result status mismatch".into(),
        ));
    }
    let result = ProvisionHoldingResult {
        id: req_text(data, "id", 200).ok_or_else(malformed)?,
        holding_id: req_text(data, "holdingId", 200).ok_or_else(malformed)?,
        slug: req_text(data, "slug", OPS_SLUG_LIMIT).ok_or_else(malformed)?,
        display_name: req_text(data, "displayName", OPS_DISPLAY_LIMIT).ok_or_else(malformed)?,
        status,
        version: req_int(data, "version", 0).ok_or_else(malformed)?,
        activated_at: req_int(data, "activatedAt", 0).ok_or_else(malformed)?,
    };
    if result.holding_id != checked.holding_id
        || result.slug != checked.slug
        || result.display_name != checked.display_name
    {
        return Err(AdminError::Unavailable(
            "provisioning result mismatch".into(),
        ));
    }
    Ok(result)
}

fn recover_dead_letter_result_of(
    data: &Value,
    checked: &RecoverDeadLetterDraft,
) -> Result<RecoverDeadLetterResult, AdminError> {
    let malformed = || AdminError::Unavailable("malformed recovery result".into());
    let status = req_text(data, "status", 32).ok_or_else(malformed)?;
    if status != "queued" {
        return Err(AdminError::Unavailable(
            "recovery result status mismatch".into(),
        ));
    }
    let previous_error = opt_text(data, "previousError", OPS_ERROR_LIMIT).ok_or_else(malformed)?;
    let result = RecoverDeadLetterResult {
        event_id: req_text(data, "eventId", OPS_EVENT_LIMIT).ok_or_else(malformed)?,
        holding_id: req_text(data, "holdingId", 200).ok_or_else(malformed)?,
        status,
        previous_attempts: req_int(data, "previousAttempts", 0).ok_or_else(malformed)?,
        previous_error,
        recovered_at: req_int(data, "recoveredAt", 0).ok_or_else(malformed)?,
    };
    if result.event_id != checked.event_id
        || result.holding_id != checked.holding_id
        || result.previous_attempts != checked.expected_attempts
        || result.previous_error != checked.expected_last_error
    {
        return Err(AdminError::Unavailable("recovery result mismatch".into()));
    }
    Ok(result)
}

fn run_migration_result_of(
    data: &Value,
    checked: &RunMigrationDraft,
) -> Result<RunMigrationResult, AdminError> {
    let malformed = || AdminError::Unavailable("malformed migration result".into());
    let status = req_text(data, "status", 32).ok_or_else(malformed)?;
    if !matches!(status.as_str(), "running" | "succeeded" | "failed") {
        return Err(malformed());
    }
    if status == "running" {
        return Err(AdminError::Conflict(
            "The previous migration run is still in progress. Refresh to see the durable receipt."
                .into(),
        ));
    }
    if status == "failed" {
        return Err(AdminError::Conflict(
            "The previous migration run failed. Refresh to see the durable receipt.".into(),
        ));
    }
    let track = req_text(data, "track", 200).ok_or_else(malformed)?;
    if track != MIGRATION_TRACK {
        return Err(malformed());
    }
    let raw_pending = data
        .get("pending")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_pending.len() > OPS_PENDING_LIMIT {
        return Err(malformed());
    }
    let mut pending = Vec::with_capacity(raw_pending.len());
    for item in raw_pending {
        pending.push(
            item.as_str()
                .filter(|value| text(value, 200))
                .map(|value| value.to_owned())
                .ok_or_else(malformed)?,
        );
    }
    let result = RunMigrationResult {
        run_id: req_text(data, "runId", 200).ok_or_else(malformed)?,
        holding_id: req_text(data, "holdingId", 200).ok_or_else(malformed)?,
        track,
        status,
        applied_before: req_int(data, "appliedBefore", 0).ok_or_else(malformed)?,
        applied_after: req_int(data, "appliedAfter", 0).ok_or_else(malformed)?,
        pending,
        finished_at: req_int(data, "finishedAt", 0).ok_or_else(malformed)?,
    };
    if result.holding_id != checked.holding_id
        || result.applied_after < result.applied_before
    {
        return Err(AdminError::Unavailable("migration result mismatch".into()));
    }
    Ok(result)
}

fn commercial_grant_json(grant: &CommercialPackageGrant) -> Value {
    serde_json::json!({
        "companyId": grant.company_id,
        "packageId": grant.package_id,
        "packageVersion": grant.package_version,
        "state": grant.state,
        "startsAt": grant.starts_at,
        "endsAt": grant.ends_at,
        "version": grant.version,
        "reason": grant.reason,
        "evidence": grant.evidence,
    })
}

fn commercial_grant_checked(
    grant: &CommercialPackageGrant,
    company_id: &str,
) -> Result<CommercialPackageGrant, AdminError> {
    let invalid = || AdminError::Invalid("Use the reviewed Company package request.".into());
    let reason = grant.reason.trim();
    let evidence = grant.evidence.trim();
    if grant.company_id != company_id
        || !text(&grant.package_id, COMMERCIAL_ID_LIMIT)
        || grant.package_version < 1
        || grant.version < 1
        || grant.starts_at < 0
        || grant.ends_at.is_some_and(|value| value < 0)
        || !matches!(grant.state.as_str(), "active" | "draining" | "inactive")
        || !(3..=COMMERCIAL_TEXT_LIMIT).contains(&reason.encode_utf16().count())
        || !text(reason, COMMERCIAL_TEXT_LIMIT)
        || !(3..=COMMERCIAL_TEXT_LIMIT).contains(&evidence.encode_utf16().count())
        || !text(evidence, COMMERCIAL_TEXT_LIMIT)
    {
        return Err(invalid());
    }
    Ok(CommercialPackageGrant {
        company_id: grant.company_id.clone(),
        package_id: grant.package_id.clone(),
        package_version: grant.package_version,
        state: grant.state.clone(),
        starts_at: grant.starts_at,
        ends_at: grant.ends_at,
        version: grant.version,
        reason: reason.to_owned(),
        evidence: evidence.to_owned(),
    })
}

fn commercial_batch_checked(
    draft: &CommercialPackageBatchDraft,
) -> Result<CommercialPackageBatchDraft, AdminError> {
    let invalid = || AdminError::Invalid("Use the reviewed Company package request.".into());
    if !text(&draft.company_id, COMMERCIAL_ID_LIMIT)
        || digest(
            &serde_json::json!({"expectedRevision": draft.expected_revision}),
            "expectedRevision",
        )
        .is_none()
        || draft.changes.is_empty()
        || draft.changes.len() > COMMERCIAL_CHANGE_LIMIT
    {
        return Err(invalid());
    }
    let mut seen = std::collections::HashSet::new();
    let mut changes = Vec::with_capacity(draft.changes.len());
    for change in &draft.changes {
        if change.expected_version < 0 || !seen.insert(change.grant.package_id.as_str()) {
            return Err(invalid());
        }
        changes.push(CommercialPackageChange {
            expected_version: change.expected_version,
            grant: commercial_grant_checked(&change.grant, &draft.company_id)?,
        });
    }
    Ok(CommercialPackageBatchDraft {
        company_id: draft.company_id.clone(),
        expected_revision: draft.expected_revision.clone(),
        changes,
    })
}

fn commercial_definition_of(row: &Value) -> Option<CommercialPackageDefinition> {
    let kind = req_text(row, "kind", 16)?;
    if !matches!(kind.as_str(), "base" | "addon") {
        return None;
    }
    Some(CommercialPackageDefinition {
        id: req_text(row, "id", COMMERCIAL_ID_LIMIT)?,
        version: req_int(row, "version", 1)?,
        product_id: req_text(row, "productId", COMMERCIAL_ID_LIMIT)?,
        kind,
        visible_capabilities: tech_text_list(
            row,
            "visibleCapabilities",
            COMMERCIAL_CAPABILITY_LIMIT,
            COMMERCIAL_ID_LIMIT,
        )?,
        included_capabilities: tech_text_list(
            row,
            "includedCapabilities",
            COMMERCIAL_CAPABILITY_LIMIT,
            COMMERCIAL_ID_LIMIT,
        )?,
        dependencies: tech_text_list(
            row,
            "dependencies",
            COMMERCIAL_PACKAGE_LIMIT,
            COMMERCIAL_ID_LIMIT,
        )?,
    })
}

fn commercial_grant_of(row: &Value, company_id: &str) -> Option<CommercialPackageGrant> {
    let grant = CommercialPackageGrant {
        company_id: req_text(row, "companyId", COMMERCIAL_ID_LIMIT)?,
        package_id: req_text(row, "packageId", COMMERCIAL_ID_LIMIT)?,
        package_version: req_int(row, "packageVersion", 1)?,
        state: req_text(row, "state", 16)?,
        starts_at: req_int(row, "startsAt", 0)?,
        ends_at: opt_int(row, "endsAt")?,
        version: req_int(row, "version", 1)?,
        reason: req_text(row, "reason", COMMERCIAL_TEXT_LIMIT)?,
        evidence: req_text(row, "evidence", COMMERCIAL_TEXT_LIMIT)?,
    };
    if grant.company_id != company_id
        || !matches!(grant.state.as_str(), "active" | "draining" | "inactive")
    {
        return None;
    }
    Some(grant)
}

fn commercial_history_of(
    row: &Value,
    company_id: &str,
) -> Option<CommercialPackageHistoryRight> {
    let right = CommercialPackageHistoryRight {
        company_id: req_text(row, "companyId", COMMERCIAL_ID_LIMIT)?,
        package_id: req_text(row, "packageId", COMMERCIAL_ID_LIMIT)?,
        package_version: req_int(row, "packageVersion", 1)?,
        source_grant_version: req_int(row, "sourceGrantVersion", 1)?,
        source_event_id: req_text(row, "sourceEventId", 200)?,
        retained_at: req_int(row, "retainedAt", 0)?,
    };
    (right.company_id == company_id).then_some(right)
}

fn commercial_company_of(row: &Value) -> Option<CommercialCompany> {
    Some(CommercialCompany {
        id: req_text(row, "id", COMMERCIAL_ID_LIMIT)?,
        slug: req_text(row, "slug", COMMERCIAL_ID_LIMIT)?,
        name: req_text(row, "name", COMMERCIAL_TEXT_LIMIT)?,
        holding_id: req_text(row, "holdingId", COMMERCIAL_ID_LIMIT)?,
        holding: req_text(row, "holding", COMMERCIAL_TEXT_LIMIT)?,
    })
}

fn commercial_companies_of(data: &Value) -> Result<CommercialCompanies, AdminError> {
    let malformed = || AdminError::Unavailable("malformed commercial companies".into());
    let can_apply = data
        .get("canApply")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let raw = data
        .get("companies")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw.len() > COMMERCIAL_COMPANY_LIMIT {
        return Err(malformed());
    }
    let mut companies = Vec::with_capacity(raw.len());
    let mut seen = std::collections::HashSet::new();
    for row in raw {
        let company = commercial_company_of(row)
            .ok_or_else(|| AdminError::Unavailable("malformed commercial company".into()))?;
        if !seen.insert((company.holding_id.clone(), company.id.clone())) {
            return Err(malformed());
        }
        companies.push(company);
    }
    Ok(CommercialCompanies {
        companies,
        can_apply,
    })
}

fn commercial_packages_overview_of(
    data: &Value,
    company_id: &str,
) -> Result<CommercialPackagesOverview, AdminError> {
    let malformed = || AdminError::Unavailable("malformed commercial packages".into());
    let got_company = req_text(data, "companyId", COMMERCIAL_ID_LIMIT).ok_or_else(malformed)?;
    if got_company != company_id {
        return Err(AdminError::Unavailable(
            "commercial packages company mismatch".into(),
        ));
    }
    let raw_grants = data
        .get("grants")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_history = data
        .get("history")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_packages = data
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_grants.len() > COMMERCIAL_GRANT_LIMIT
        || raw_history.len() > COMMERCIAL_GRANT_LIMIT
        || raw_packages.len() > COMMERCIAL_PACKAGE_LIMIT
        || raw_packages.is_empty()
    {
        return Err(malformed());
    }
    let mut grants = Vec::with_capacity(raw_grants.len());
    for row in raw_grants {
        grants.push(
            commercial_grant_of(row, company_id)
                .ok_or_else(|| AdminError::Unavailable("malformed commercial package grant".into()))?,
        );
    }
    let mut history = Vec::with_capacity(raw_history.len());
    for row in raw_history {
        history.push(
            commercial_history_of(row, company_id)
                .ok_or_else(|| AdminError::Unavailable("malformed commercial package history".into()))?,
        );
    }
    let mut packages = Vec::with_capacity(raw_packages.len());
    for row in raw_packages {
        packages.push(
            commercial_definition_of(row)
                .ok_or_else(|| AdminError::Unavailable("malformed commercial package definition".into()))?,
        );
    }
    Ok(CommercialPackagesOverview {
        company_id: got_company,
        revision: digest(data, "revision").ok_or_else(malformed)?,
        grants,
        history,
        packages,
        billing_mode: req_text(data, "billingMode", 16).ok_or_else(malformed)?,
        observed_at: req_int(data, "observedAt", 0).ok_or_else(malformed)?,
    })
}

fn commercial_changes_of(row: &Value, company_id: &str) -> Option<Vec<CommercialPackageChange>> {
    let raw = row.as_array()?;
    if raw.is_empty() || raw.len() > COMMERCIAL_CHANGE_LIMIT {
        return None;
    }
    let mut changes = Vec::with_capacity(raw.len());
    let mut seen = std::collections::HashSet::new();
    for item in raw {
        let mut grant = commercial_grant_of(item.get("grant")?, company_id)?;
        grant.reason = grant.reason.trim().to_owned();
        grant.evidence = grant.evidence.trim().to_owned();
        let change = CommercialPackageChange {
            expected_version: req_int(item, "expectedVersion", 0)?,
            grant,
        };
        if !seen.insert(change.grant.package_id.clone()) {
            return None;
        }
        changes.push(change);
    }
    Some(changes)
}

fn commercial_changes_eq(
    got: &[CommercialPackageChange],
    want: &[CommercialPackageChange],
) -> bool {
    let mut got = got.to_vec();
    let mut want = want.to_vec();
    got.sort_by(|a, b| a.grant.package_id.cmp(&b.grant.package_id));
    want.sort_by(|a, b| a.grant.package_id.cmp(&b.grant.package_id));
    got == want
}

fn commercial_packages_preview_of(
    data: &Value,
    checked: &CommercialPackageBatchDraft,
    key: &str,
) -> Result<CommercialPackagesPreview, AdminError> {
    let malformed = || AdminError::Unavailable("malformed commercial packages preview".into());
    let mismatch = || AdminError::Unavailable("commercial packages preview scope mismatch".into());
    let request = data.get("request").ok_or_else(malformed)?;
    let request_changes = commercial_changes_of(
        request.get("changes").ok_or_else(malformed)?,
        &checked.company_id,
    )
    .ok_or_else(malformed)?;
    if req_text(request, "companyId", COMMERCIAL_ID_LIMIT).ok_or_else(malformed)?
        != checked.company_id
        || digest(request, "expectedRevision").ok_or_else(malformed)?
            != checked.expected_revision
        || req_text(request, "idempotencyKey", 128).ok_or_else(malformed)? != key
        || !commercial_changes_eq(&request_changes, &checked.changes)
    {
        return Err(mismatch());
    }
    let comparison = data.get("comparison").ok_or_else(malformed)?;
    let got_company =
        req_text(comparison, "companyId", COMMERCIAL_ID_LIMIT).ok_or_else(malformed)?;
    let got_revision = digest(comparison, "expectedRevision").ok_or_else(malformed)?;
    if got_company != checked.company_id || got_revision != checked.expected_revision {
        return Err(mismatch());
    }
    let comparison_changes = commercial_changes_of(
        comparison.get("changes").ok_or_else(malformed)?,
        &checked.company_id,
    )
    .ok_or_else(malformed)?;
    if !commercial_changes_eq(&comparison_changes, &checked.changes) {
        return Err(mismatch());
    }
    let raw_before = comparison
        .get("before")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let raw_after = comparison
        .get("after")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_before.len() > COMMERCIAL_GRANT_LIMIT || raw_after.len() > COMMERCIAL_GRANT_LIMIT {
        return Err(malformed());
    }
    let mut before = Vec::with_capacity(raw_before.len());
    for row in raw_before {
        before.push(
            commercial_grant_of(row, &checked.company_id)
                .ok_or_else(|| AdminError::Unavailable("malformed commercial package grant".into()))?,
        );
    }
    let mut after = Vec::with_capacity(raw_after.len());
    for row in raw_after {
        after.push(
            commercial_grant_of(row, &checked.company_id)
                .ok_or_else(|| AdminError::Unavailable("malformed commercial package grant".into()))?,
        );
    }
    let mut expected = std::collections::BTreeMap::new();
    for grant in &before {
        if expected
            .insert(grant.package_id.clone(), grant.clone())
            .is_some()
        {
            return Err(malformed());
        }
    }
    let mut seen = std::collections::HashSet::new();
    for grant in &after {
        if !seen.insert(grant.package_id.as_str()) {
            return Err(malformed());
        }
    }
    for change in &comparison_changes {
        expected.insert(change.grant.package_id.clone(), change.grant.clone());
    }
    after.sort_by(|a, b| a.package_id.cmp(&b.package_id));
    if expected.into_values().collect::<Vec<_>>() != after {
        return Err(mismatch());
    }
    let review = data.get("review").ok_or_else(malformed)?;
    let token = req_text(review, "token", 8192).ok_or_else(malformed)?;
    if token.is_empty() {
        return Err(malformed());
    }
    Ok(CommercialPackagesPreview {
        company_id: got_company,
        expected_revision: got_revision,
        before,
        after,
        review_token: token,
        review_expires_at: req_int(review, "expiresAt", 0).ok_or_else(malformed)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context as TaskContext, Poll, Waker};

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone)]
    struct Rec {
        calls: std::sync::Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: std::sync::Arc<Result<(u16, String), String>>,
    }

    impl Rec {
        fn posting(status: u16, body: &str) -> Self {
            Self {
                calls: std::sync::Arc::new(Mutex::new(Vec::new())),
                reply: std::sync::Arc::new(Ok((status, body.to_owned()))),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl Transport for Rec {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            Err("get is not used by field sync".to_owned())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .expect("calls")
                .push((body.to_owned(), url.to_owned(), headers.to_vec()));
            match self.reply.as_ref() {
                Ok((status, reply)) => Ok(TransportResponse {
                    status: *status,
                    body: reply.clone(),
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
            Err("patch is not used by field sync".to_owned())
        }
    }

    fn draft(direction: FieldSyncDirection) -> FieldSyncDraft {
        FieldSyncDraft {
            connection_id: "conn-1".into(),
            person_id: "person-1".into(),
            direction,
            reason: "Sync reviewed fields".into(),
        }
    }

    fn http(rec: Rec) -> HttpAdminPort<Rec> {
        HttpAdminPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
    }

    #[test]
    fn field_preview_posts_without_token_and_parses_changes() {
        let body = format!(
            "{{\"data\":{{\"previewToken\":\"{TOKEN}\",\"personName\":\"Ada Lovelace\",\"changes\":[{{\"label\":\"Title\",\"from\":\"Engineer\",\"to\":\"Director\"}},{{\"label\":\"Phone\",\"from\":null,\"to\":\"555-1\"}}]}}}}"
        );
        let rec = Rec::posting(200, &body);
        let port = http(rec.clone());
        let got = run(port.preview_field_sync(
            &draft(FieldSyncDirection::Write),
            "field-preview-key-1",
        ))
        .expect("field preview");
        assert_eq!(got.token, TOKEN);
        assert_eq!(got.person_name, "Ada Lovelace");
        assert_eq!(
            got.changes,
            vec![
                FieldSyncChange {
                    label: "Title".into(),
                    from: "Engineer".into(),
                    to: "Director".into(),
                },
                FieldSyncChange {
                    label: "Phone".into(),
                    from: String::new(),
                    to: "555-1".into(),
                },
            ]
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/technology/directory/fields/preview"
        );
        assert!(calls[0].0.contains(r#""connectionId":"conn-1""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""personId":"person-1""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""direction":"write""#), "{}", calls[0].0);
        assert!(!calls[0].0.contains("previewToken"), "{}", calls[0].0);
        assert!(calls[0].2.iter().any(|(name, value)| {
            name == "idempotency-key" && value == "field-preview-key-1"
        }));
    }

    #[test]
    fn field_sync_write_posts_token_and_parses_review_receipt() {
        let body = "{\"data\":{\"id\":\"op-7\",\"reviewId\":\"rev-3\",\"status\":\"pending_review\"}}";
        let rec = Rec::posting(200, body);
        let port = http(rec.clone());
        let got = run(port.sync_fields(
            &draft(FieldSyncDirection::Write),
            TOKEN,
            "field-sync-key-1",
        ))
        .expect("field sync write");
        assert_eq!(
            got,
            FieldSyncReceipt::Write {
                id: "op-7".into(),
                review_id: "rev-3".into(),
                status: "pending_review".into(),
            }
        );
        let calls = rec.calls();
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/technology/directory/fields/sync"
        );
        assert!(calls[0].0.contains(&format!(r#""previewToken":"{TOKEN}""#)), "{}", calls[0].0);
    }

    #[test]
    fn field_sync_read_parses_impact_and_rejects_person_mismatch() {
        let impact = "\"impact\":{\"membersAdded\":[\"Ada → Team\"],\"membersRemoved\":[],\"accessRemoved\":[],\"accessPending\":[],\"accessBlocked\":[],\"matchingPeople\":[]}";
        let body = format!(
            "{{\"data\":{{\"id\":\"person-1\",\"previewToken\":\"{TOKEN}\",{impact}}}}}"
        );
        let rec = Rec::posting(200, &body);
        let port = http(rec.clone());
        let got = run(port.sync_fields(
            &draft(FieldSyncDirection::Read),
            TOKEN,
            "field-sync-read-1",
        ))
        .expect("field sync read");
        assert_eq!(
            got,
            FieldSyncReceipt::Read {
                id: "person-1".into(),
                token: TOKEN.into(),
                impact: FieldSyncImpact {
                    members_added: vec!["Ada → Team".into()],
                    members_removed: Vec::new(),
                    access_removed: Vec::new(),
                    access_pending: Vec::new(),
                    access_blocked: Vec::new(),
                    matching_people: Vec::new(),
                },
            }
        );
        let wrong = format!(
            "{{\"data\":{{\"id\":\"person-2\",\"previewToken\":\"{TOKEN}\",{impact}}}}}"
        );
        let rec = Rec::posting(200, &wrong);
        let port = http(rec);
        assert_eq!(
            run(port.sync_fields(
                &draft(FieldSyncDirection::Read),
                TOKEN,
                "field-sync-read-2",
            ))
            .expect_err("person mismatch must fail"),
            AdminError::Unavailable("field sync receipt person mismatch".into())
        );
    }

    #[test]
    fn field_sync_validation_fails_without_transport() {
        let rec = Rec::posting(200, "{}");
        let port = http(rec.clone());
        let mut short = draft(FieldSyncDirection::Read);
        short.reason = "no".into();
        assert!(run(port.preview_field_sync(&short, "field-preview-key-2")).is_err());
        let mut blank = draft(FieldSyncDirection::Read);
        blank.connection_id = String::new();
        assert!(run(port.preview_field_sync(&blank, "field-preview-key-3")).is_err());
        assert!(run(port.sync_fields(
            &draft(FieldSyncDirection::Read),
            "not-a-token",
            "field-sync-key-2",
        ))
        .is_err());
        assert!(run(port.sync_fields(
            &draft(FieldSyncDirection::Read),
            TOKEN,
            "bad key",
        ))
        .is_err());
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn field_preview_rejects_malformed_results() {
        let empty = format!(
            "{{\"data\":{{\"previewToken\":\"{TOKEN}\",\"personName\":\"Ada\",\"changes\":[]}}}}"
        );
        let rec = Rec::posting(200, &empty);
        let port = http(rec);
        assert_eq!(
            run(port.preview_field_sync(
                &draft(FieldSyncDirection::Read),
                "field-preview-key-4",
            ))
            .expect_err("empty changes must fail"),
            AdminError::Unavailable("malformed field sync preview".into())
        );
        let missing = format!(
            "{{\"data\":{{\"previewToken\":\"{TOKEN}\",\"personName\":\"Ada\",\"changes\":[{{\"label\":\"Title\",\"to\":\"Director\"}}]}}}}"
        );
        let rec = Rec::posting(200, &missing);
        let port = http(rec);
        assert!(run(port.preview_field_sync(
            &draft(FieldSyncDirection::Read),
            "field-preview-key-5",
        ))
        .is_err());
    }

    #[test]
    fn session_key_reuse_with_different_payload_is_blocked_locally() {
        let rec = Rec::posting(
            200,
            r#"{"data":{"id":"s-1","version":4,"action":"hold"}}"#,
        );
        let port = http(rec.clone());
        let first = run(port.change_session(
            "s-1",
            SessionAction::Hold,
            3,
            "legal review",
            "session-key-1",
        ))
        .expect("first session change");
        assert_eq!(first.version, 4);
        assert!(run(port.change_session(
            "s-1",
            SessionAction::Hold,
            3,
            "legal review",
            "session-key-1",
        ))
        .is_ok());
        assert_eq!(rec.calls().len(), 2);
        assert_eq!(
            run(port.change_session(
                "s-1",
                SessionAction::Hold,
                3,
                "changed reason",
                "session-key-1",
            ))
            .expect_err("same key with a different payload must fail"),
            AdminError::Conflict(
                "This command key belongs to a different request.".into()
            )
        );
        assert_eq!(rec.calls().len(), 2);
        let down = Rec {
            calls: std::sync::Arc::new(Mutex::new(Vec::new())),
            reply: std::sync::Arc::new(Err("connection refused".to_owned())),
        };
        let port = http(down.clone());
        assert_eq!(
            run(port.change_session(
                "s-1",
                SessionAction::Hold,
                3,
                "legal review",
                "session-key-2",
            ))
            .expect_err("lost response must fail"),
            AdminError::Unavailable("connection refused".into())
        );
        assert_eq!(
            run(port.change_session(
                "s-1",
                SessionAction::Expire,
                3,
                "legal review",
                "session-key-2",
            ))
            .expect_err("same key with a different payload must fail after a lost response"),
            AdminError::Conflict(
                "This command key belongs to a different request.".into()
            )
        );
        assert_eq!(down.calls().len(), 1);
        assert!(run(port.change_session(
            "s-1",
            SessionAction::Hold,
            3,
            "legal review",
            "session-key-2",
        ))
        .is_err());
        assert_eq!(down.calls().len(), 2);
    }

    #[test]
    fn session_key_ledger_is_scoped_by_context() {
        let rec = Rec::posting(
            200,
            r#"{"data":{"id":"s-1","version":4,"action":"hold"}}"#,
        );
        let first = Context::new("co1", "asg1", 7, 3, None, None).expect("context");
        let second = Context::new("co2", "asg2", 7, 3, None, None).expect("context");
        let port = http(rec.clone())
            .with_context(first.clone())
            .with_context_user("u-1");
        run(port.change_session(
            "s-1",
            SessionAction::Hold,
            3,
            "legal review",
            "session-key-9",
        ))
        .expect("first scope session change");
        let port = port.with_context(second);
        run(port.change_session(
            "s-1",
            SessionAction::Hold,
            3,
            "changed reason",
            "session-key-9",
        ))
        .expect("second scope reuses key with its own payload");
        assert_eq!(rec.calls().len(), 2);
        let port = port.with_context(first);
        assert_eq!(
            run(port.change_session(
                "s-1",
                SessionAction::Hold,
                3,
                "changed reason",
                "session-key-9",
            ))
            .expect_err("first scope keeps its own payload binding"),
            AdminError::Conflict("This command key belongs to a different request.".into())
        );
        assert_eq!(rec.calls().len(), 2);
    }

    #[test]
    fn session_key_released_after_definitive_rejection() {
        let rec = Rec::posting(
            400,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"bad session change"}}"#,
        );
        let port = http(rec.clone());
        assert_eq!(
            run(port.change_session(
                "s-1",
                SessionAction::Hold,
                3,
                "legal review",
                "session-key-7",
            ))
            .expect_err("definitive rejection must fail"),
            AdminError::Invalid("bad session change".into())
        );
        assert_eq!(
            run(port.change_session(
                "s-1",
                SessionAction::Hold,
                3,
                "changed reason",
                "session-key-7",
            ))
            .expect_err("corrected retry must reach the server"),
            AdminError::Invalid("bad session change".into())
        );
        assert_eq!(rec.calls().len(), 2);
    }

    #[test]
    fn session_key_retained_after_ack_with_unreadable_receipt() {
        let rec = Rec::posting(200, r#"{"context":{}}"#);
        let port = http(rec.clone());
        assert_eq!(
            run(port.change_session(
                "s-1",
                SessionAction::Hold,
                3,
                "legal review",
                "session-key-8",
            ))
            .expect_err("acknowledged write with unreadable receipt must fail"),
            AdminError::Unavailable("missing data envelope".into())
        );
        assert_eq!(
            run(port.change_session(
                "s-1",
                SessionAction::Hold,
                3,
                "changed reason",
                "session-key-8",
            ))
            .expect_err("different payload under the same key must stay blocked"),
            AdminError::Conflict("This command key belongs to a different request.".into())
        );
        assert_eq!(rec.calls().len(), 1);
        assert_eq!(
            run(port.change_session(
                "s-1",
                SessionAction::Hold,
                3,
                "legal review",
                "session-key-8",
            ))
            .expect_err("same payload retry must fail the same way"),
            AdminError::Unavailable("missing data envelope".into())
        );
        assert_eq!(rec.calls().len(), 2);
    }

    #[derive(Clone)]
    struct GetRec {
        calls: std::sync::Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: std::sync::Arc<Result<(u16, String), String>>,
    }

    impl GetRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                calls: std::sync::Arc::new(Mutex::new(Vec::new())),
                reply: std::sync::Arc::new(Ok((status, body.to_owned()))),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl Transport for GetRec {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .expect("calls")
                .push(("GET".to_owned(), url.to_owned(), headers.to_vec()));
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
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used by executive usage".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by executive usage".to_owned())
        }
    }

    fn http_get(rec: GetRec) -> HttpAdminPort<GetRec> {
        HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
    }

    fn usage_ctx() -> Context {
        Context::new("co1", "asg1", 7, 3, None, None).expect("context")
    }

    const USAGE_BODY: &str = r#"{"companyId":"co1","month":"2026-06","generationJobs":9}"#;

    #[test]
    fn executive_usage_reads_platform_route_with_company_context() {
        let rec = GetRec::new(200, USAGE_BODY);
        let port = http_get(rec.clone()).with_context(usage_ctx());
        let usage = run(port.get_executive_usage("2026-06")).expect("usage");
        assert_eq!(usage.company_id, "co1");
        assert_eq!(usage.month, "2026-06");
        assert_eq!(usage.generation_jobs, 9);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/platform/usage/executive?month=2026-06"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "x-erpx-context-company" && value == "co1"));
    }

    const FEEDBACK_SETTINGS_BODY: &str = r#"{"data":{"policy":null,"usage":{"requests":1},"files":{"bytes":2},"invites":[],"feedback":[{"id":"k1","body":"Needs a retry button","created_at":5},{"id":"k2","body":"First line\nsecond line","created_at":6}],"reports":[{"id":"r1","reason":"spam","post_id":"p1","state":"published"},{"id":"r2","reason":"abuse","post_id":"p2","state":"hidden"}],"billing":null}}"#;

    #[test]
    fn feedback_workspace_reads_beta_settings_route_and_parses_rows() {
        let rec = GetRec::new(200, FEEDBACK_SETTINGS_BODY);
        let port = http_get(rec.clone());
        let got = run(port.get_feedback_workspace()).expect("feedback workspace");
        assert_eq!(
            got.feedback,
            vec![
                BetaFeedbackRow {
                    id: "k1".into(),
                    body: "Needs a retry button".into(),
                },
                BetaFeedbackRow {
                    id: "k2".into(),
                    body: "First line\nsecond line".into(),
                },
            ]
        );
        assert_eq!(
            got.reports,
            vec![
                BetaReportRow {
                    id: "r1".into(),
                    post_id: "p1".into(),
                    reason: "spam".into(),
                    state: "published".into(),
                },
                BetaReportRow {
                    id: "r2".into(),
                    post_id: "p2".into(),
                    reason: "abuse".into(),
                    state: "hidden".into(),
                },
            ]
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/beta/settings"
        );
    }

    #[test]
    fn feedback_workspace_rejects_malformed_and_duplicate_rows() {
        for body in [
            r#"{"data":{"feedback":[{"id":"k1","body":"ok"}],"reports":[{"id":"r1","reason":"spam","post_id":"p1","state":"published"},{"id":"r1","reason":"spam","post_id":"p2","state":"hidden"}]}}"#,
            r#"{"data":{"feedback":[{"id":"k1","body":"ok"},{"id":"k1","body":"again"}],"reports":[]}}"#,
            r#"{"data":{"feedback":[{"id":"k1"}],"reports":[]}}"#,
            r#"{"data":{"reports":[]}}"#,
        ] {
            let rec = GetRec::new(200, body);
            let port = http_get(rec.clone());
            assert!(
                run(port.get_feedback_workspace()).is_err(),
                "must fail closed: {body}"
            );
        }
    }

    #[test]
    fn create_feedback_trims_body_posts_with_key_and_returns_id() {
        let rec = Rec::posting(200, r#"{"data":{"id":"feedback-key-1"}}"#);
        let port = http(rec.clone());
        let id = run(port.create_feedback("  hello beta  ", "feedback-key-1")).expect("feedback id");
        assert_eq!(id, "feedback-key-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, r#"{"body":"hello beta"}"#);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/beta/feedback"
        );
        assert!(
            calls[0]
                .2
                .iter()
                .any(|(name, value)| name == "idempotency-key" && value == "feedback-key-1")
        );
    }

    #[test]
    fn create_feedback_rejects_blank_oversized_and_keyless_without_a_call() {
        let rec = Rec::posting(200, r#"{"data":{"id":"feedback-key-1"}}"#);
        let port = http(rec.clone());
        assert!(run(port.create_feedback("   ", "feedback-key-1")).is_err());
        let long = "x".repeat(3001);
        assert!(run(port.create_feedback(&long, "feedback-key-1")).is_err());
        assert!(run(port.create_feedback("hello", "bad key")).is_err());
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn feedback_body_of_trims_and_bounds_like_the_server() {
        assert_eq!(feedback_body_of("  hello  ").expect("trimmed"), "hello");
        assert!(feedback_body_of(&"x".repeat(3000)).is_ok());
        assert!(feedback_body_of(&"x".repeat(3001)).is_err());
        assert!(feedback_body_of("").is_err());
    }

    #[test]
    fn feedback_reports_read_needs_the_holding_owner_role() {
        let owner = Access {
            role: Some("holding_owner".into()),
            ..Access::none()
        };
        assert!(can_read_feedback_reports(&owner));
        for role in [None, Some("employee".into()), Some("it_admin".into())] {
            let other = Access {
                role,
                ..Access::none()
            };
            assert!(!can_read_feedback_reports(&other));
        }
    }

    const USAGE_REPORT_BODY: &str = r#"{"data":{"month":"2026-06","scope":"platform","holdings":[{"holdingId":"h001","holdingName":"Acme Group","companies":[{"companyId":"c1","companyName":"Acme Co","branches":[{"branchId":"b1","branchName":"Bangkok"}]}]}],"items":[{"id":"key-ai-1","holdingId":"h001","companyId":"c1","companyName":"Acme Co","branchId":"b1","branchName":"Bangkok","type":"ai","quantity":8,"unit":"tokens","period":"2026-06","source":"AI provider","pricingStatus":"unpriced","estimatedSatang":null,"fundingSource":"erpx","inputTokens":5,"outputTokens":3,"averageDailyBytes":0,"gatewayStatus":"succeeded","provider":"prov","unitsJson":"{}","costStatus":"verified","verifiedCostSatang":120,"costEvidenceKey":"ev1","costReconciledAt":null,"requestStatus":"succeeded"}],"measured":true,"coverage":"partial","accounts":[],"unavailable":[]}}"#;

    #[test]
    fn usage_item_scoped_read_uses_platform_billing_route() {
        let rec = GetRec::new(200, USAGE_REPORT_BODY);
        let port = http_get(rec.clone()).with_context(usage_ctx());
        assert_eq!(
            run(port.get_usage_item("2026-06", "key-ai-1")).expect("usage item"),
            Some(UsageItem {
                id: "key-ai-1".into(),
                holding_id: "h001".into(),
                company_id: "c1".into(),
                company_name: "Acme Co".into(),
                branch_id: Some("b1".into()),
                branch_name: Some("Bangkok".into()),
                kind: "ai".into(),
                quantity: 8,
                unit: "tokens".into(),
                period: "2026-06".into(),
                source: "AI provider".into(),
                pricing_status: "unpriced".into(),
                funding_source: "erpx".into(),
                input_tokens: 5,
                output_tokens: 3,
                average_daily_bytes: 0,
                request_status: Some("succeeded".into()),
                gateway_status: Some("succeeded".into()),
                provider: Some("prov".into()),
                cost_status: "verified".into(),
                verified_cost_satang: Some(120),
                cost_evidence_key: Some("ev1".into()),
                cost_reconciled_at: None,
            })
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/platform/billing/usage?month=2026-06"
        );
        let port = http_get(GetRec::new(200, USAGE_REPORT_BODY)).with_context(usage_ctx());
        assert_eq!(run(port.get_usage_item("2026-06", "missing")).expect("missing"), None);
        let rec = GetRec::new(200, USAGE_REPORT_BODY);
        let port = http_get(rec.clone()).with_context(usage_ctx());
        assert_eq!(
            run(port.get_usage_item("2026-13", "key-ai-1")).expect_err("invalid month must fail"),
            AdminError::Invalid("Use a UTC month as YYYY-MM.".into())
        );
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn usage_group_scoped_reads_cover_holding_company_branch_and_unassigned() {
        let port = http_get(GetRec::new(200, USAGE_REPORT_BODY)).with_context(usage_ctx());
        assert_eq!(
            run(port.get_usage_group("2026-06", "h001")).expect("holding group"),
            Some(UsageGroup {
                id: "h001".into(),
                name: "Acme Group".into(),
                period: "2026-06".into(),
                holding_id: "h001".into(),
                company_id: None,
                branch_id: None,
                unassigned: false,
            })
        );
        let port = http_get(GetRec::new(200, USAGE_REPORT_BODY)).with_context(usage_ctx());
        assert_eq!(
            run(port.get_usage_group("2026-06", "b1")).expect("branch group"),
            Some(UsageGroup {
                id: "b1".into(),
                name: "Bangkok".into(),
                period: "2026-06".into(),
                holding_id: "h001".into(),
                company_id: Some("c1".into()),
                branch_id: Some("b1".into()),
                unassigned: false,
            })
        );
        let port = http_get(GetRec::new(200, USAGE_REPORT_BODY)).with_context(usage_ctx());
        assert_eq!(
            run(port.get_usage_group("2026-06", "c1:unassigned")).expect("unassigned group"),
            Some(UsageGroup {
                id: "c1:unassigned".into(),
                name: "Company-wide / unassigned Branch".into(),
                period: "2026-06".into(),
                holding_id: "h001".into(),
                company_id: Some("c1".into()),
                branch_id: None,
                unassigned: true,
            })
        );
        let port = http_get(GetRec::new(200, USAGE_REPORT_BODY)).with_context(usage_ctx());
        assert_eq!(run(port.get_usage_group("2026-06", "missing")).expect("missing"), None);
    }

    #[test]
    fn usage_scoped_reads_reject_mismatched_and_duplicate_records() {
        let wrong_month =
            USAGE_REPORT_BODY.replacen(r#""month":"2026-06""#, r#""month":"2026-05""#, 1);
        assert_ne!(wrong_month, USAGE_REPORT_BODY);
        let port = http_get(GetRec::new(200, &wrong_month)).with_context(usage_ctx());
        assert_eq!(
            run(port.get_usage_item("2026-06", "key-ai-1"))
                .expect_err("month mismatch must fail"),
            AdminError::Unavailable("usage report month mismatch".into())
        );
        let wrong_period =
            USAGE_REPORT_BODY.replace(r#""period":"2026-06""#, r#""period":"2026-05""#);
        assert_ne!(wrong_period, USAGE_REPORT_BODY);
        let port = http_get(GetRec::new(200, &wrong_period)).with_context(usage_ctx());
        assert_eq!(
            run(port.get_usage_item("2026-06", "key-ai-1")).expect_err("period mismatch must fail"),
            AdminError::Unavailable("malformed usage item row".into())
        );
        let item = r#""items":[{"id":"key-ai-1""#;
        let duplicated = USAGE_REPORT_BODY.replacen(
            r#""requestStatus":"succeeded"}]"#,
            r#""requestStatus":"succeeded"},{"id":"key-ai-1","holdingId":"h001","companyId":"c1","companyName":"Acme Co","branchId":"b1","branchName":"Bangkok","type":"ai","quantity":1,"unit":"tokens","period":"2026-06","source":"AI provider","pricingStatus":"unpriced","estimatedSatang":null,"fundingSource":"erpx","inputTokens":1,"outputTokens":0,"averageDailyBytes":0,"gatewayStatus":"succeeded","provider":"prov","unitsJson":"{}","costStatus":"verified","verifiedCostSatang":null,"costEvidenceKey":null,"costReconciledAt":null,"requestStatus":"succeeded"}]"#,
            1,
        );
        assert_ne!(duplicated, USAGE_REPORT_BODY);
        assert!(duplicated.contains(item));
        let port = http_get(GetRec::new(200, &duplicated)).with_context(usage_ctx());
        assert_eq!(
            run(port.get_usage_item("2026-06", "key-ai-1")).expect_err("duplicate item must fail"),
            AdminError::Unavailable("duplicate usage item record".into())
        );
        let dup_group = USAGE_REPORT_BODY.replacen(
            r#""holdings":[{"holdingId":"h001""#,
            r#""holdings":[{"holdingId":"h002","holdingName":"Other","companies":[{"companyId":"c1","companyName":"Acme Co","branches":[]}]},{"holdingId":"h001""#,
            1,
        );
        assert_ne!(dup_group, USAGE_REPORT_BODY);
        let port = http_get(GetRec::new(200, &dup_group)).with_context(usage_ctx());
        assert_eq!(
            run(port.get_usage_group("2026-06", "c1")).expect_err("duplicate group must fail"),
            AdminError::Unavailable("duplicate usage group record".into())
        );
    }

    #[test]
    fn send_headers_drop_stale_window_authority_headers() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let stale = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let rec = GetRec::new(200, USAGE_BODY);
        let port = HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                stale("x-erpx-context-company", "stale-co"),
                stale("x-erpx-requested-company", "stale-req"),
                stale("x-erpx-workspace-branch", "stale-branch"),
                stale("x-erpx-workspace-department", "stale-dept"),
                stale("X-ERPX-Context-Module", "stale-module"),
                stale("x-erpx-context-destination", "stale-dest"),
                stale("x-erpx-context-proof", "stale-proof"),
                stale("x-erpx-context-role", "stale-role"),
                stale("x-erpx-context-roles", "stale-roles"),
                stale("x-erpx-context-record", "stale-record"),
                stale("X-ERPX-CONTEXT-RECORD", "stale-record-2"),
                stale("x-erpx-context-user", "stale-user"),
                stale("authorization", "Bearer kept"),
                stale("x-custom", "kept"),
            ],
            rec.clone(),
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), Some("ops".to_owned()))
                .expect("context")
                .with_module("sales"),
        )
        .with_context_user("u-1");
        let _ = run(port.get_executive_usage("2026-06")).expect("usage");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let headers = &calls[0].2;
        assert_eq!(values(headers, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(headers, "x-erpx-workspace-branch"), vec!["bkk"]);
        assert_eq!(values(headers, "x-erpx-workspace-department"), vec!["ops"]);
        assert_eq!(values(headers, "x-erpx-context-user"), vec!["u-1"]);
        for name in [
            "x-erpx-requested-company",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-context-record",
        ] {
            assert!(values(headers, name).is_empty(), "{name}");
        }
        assert_eq!(values(headers, "authorization"), vec!["Bearer kept"]);
        assert_eq!(values(headers, "x-custom"), vec!["kept"]);
        let bare = HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                stale("x-erpx-requested-company", "stale-req"),
                stale("x-erpx-context-role", "stale-role"),
                stale("x-erpx-context-company", "stale-co"),
                stale("x-erpx-context-record", "stale-record"),
            ],
            GetRec::new(200, USAGE_BODY),
        );
        let headers = bare.send_headers();
        assert!(values(&headers, "x-erpx-requested-company").is_empty());
        assert!(values(&headers, "x-erpx-context-role").is_empty());
        assert!(values(&headers, "x-erpx-context-company").is_empty());
        assert!(values(&headers, "x-erpx-context-record").is_empty());
    }

    #[test]
    fn post_drops_stale_context_record() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let body = format!(
            "{{\"data\":{{\"previewToken\":\"{TOKEN}\",\"personName\":\"Ada Lovelace\",\"changes\":[{{\"label\":\"Title\",\"from\":\"Engineer\",\"to\":\"Director\"}}]}}}}"
        );
        let rec = Rec::posting(200, &body);
        let port = HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-context-record".to_owned(), "stale-record".to_owned()),
                ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-record-2".to_owned()),
                ("authorization".to_owned(), "Bearer kept".to_owned()),
            ],
            rec.clone(),
        )
        .with_context(usage_ctx())
        .with_context_user("u-1");
        let _ = run(port.preview_field_sync(
            &draft(FieldSyncDirection::Write),
            "field-preview-key-1",
        ))
        .expect("field preview");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let headers = &calls[0].2;
        assert!(values(headers, "x-erpx-context-record").is_empty());
        assert_eq!(values(headers, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(headers, "x-erpx-context-user"), vec!["u-1"]);
        assert_eq!(values(headers, "authorization"), vec!["Bearer kept"]);
        assert_eq!(
            values(headers, "idempotency-key"),
            vec!["field-preview-key-1"]
        );
    }

    #[test]
    fn context_user_rejected_replacement_clears_prior_actor() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let base = || {
            HttpAdminPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![
                    ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                    ("authorization".to_owned(), "Bearer kept".to_owned()),
                ],
                GetRec::new(200, USAGE_BODY),
            )
            .with_context(usage_ctx())
        };
        let emptied = base().with_context_user("u-1").with_context_user("");
        assert!(values(&emptied.send_headers(), "x-erpx-context-user").is_empty());
        assert_eq!(
            values(&emptied.send_headers(), "authorization"),
            vec!["Bearer kept"]
        );
        let invalid = base()
            .with_context_user("u-1")
            .with_context_user("bad\nuser");
        assert!(values(&invalid.send_headers(), "x-erpx-context-user").is_empty());
        let too_long = base()
            .with_context_user("u-1")
            .with_context_user("x".repeat(257));
        assert!(values(&too_long.send_headers(), "x-erpx-context-user").is_empty());
        let preserved = base().with_context_user("u-1").with_context(usage_ctx());
        assert_eq!(
            values(&preserved.send_headers(), "x-erpx-context-user"),
            vec!["u-1"]
        );
        let governed_body = r#"{"data":{"agents":[],"pools":[],"assignments":[],"versions":[]},"context":{"permissions":["ai.manage"],"modules":[],"assignmentScopeKind":"holding","edition":"community","role":"platform_admin"}}"#;
        let governed = http_get(GetRec::new(200, governed_body))
            .with_context(usage_ctx())
            .with_context_user("u-1");
        run(governed.get_governance_workspace()).expect("governance");
        assert!(run(governed.access()).expect("access").ai_manage);
        let cleared = governed.with_context_user("x".repeat(257));
        assert!(values(&cleared.send_headers(), "x-erpx-context-user").is_empty());
        assert_eq!(run(cleared.access()).expect("access"), Access::none());
        let replaced = base().with_context_user("u-1").with_context_user("u-2");
        assert_eq!(
            values(&replaced.send_headers(), "x-erpx-context-user"),
            vec!["u-2"]
        );
    }

    #[test]
    fn scope_switch_clears_captured_access() {
        let body = r#"{"data":{"agents":[],"pools":[],"assignments":[],"versions":[]},"context":{"permissions":["ai.manage"],"modules":[],"assignmentScopeKind":"holding","edition":"community","role":"platform_admin"}}"#;
        let rec = GetRec::new(200, body);
        let port = http_get(rec.clone())
            .with_context(usage_ctx())
            .with_context_user("u-1");
        run(port.get_governance_workspace()).expect("governance");
        assert!(run(port.access()).expect("access").ai_manage);
        let same = port.with_context(usage_ctx()).with_context_user("u-1");
        assert!(run(same.access()).expect("access").ai_manage);
        let switched = same.with_context(
            Context::new("co2", "asg2", 7, 3, Some("dxb".to_owned()), None).expect("context"),
        );
        assert_eq!(run(switched.access()).expect("access"), Access::none());
        let actor = switched.with_context_user("u-2");
        run(actor.get_governance_workspace()).expect("governance");
        assert!(run(actor.access()).expect("access").ai_manage);
        let acted = actor.with_context_user("u-3");
        assert_eq!(run(acted.access()).expect("access"), Access::none());
    }

    #[test]
    fn executive_usage_validation_fails_without_transport() {
        let rec = GetRec::new(200, USAGE_BODY);
        let port = http_get(rec.clone()).with_context(usage_ctx());
        for bad in ["", "2026-13", "2026-00", "2026-1", "0000-01", "2026/06"] {
            assert!(
                run(port.get_executive_usage(bad)).is_err(),
                "month {bad} must fail"
            );
        }
        let bare = http_get(GetRec::new(200, USAGE_BODY));
        assert!(run(bare.get_executive_usage("2026-06")).is_err());
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn executive_usage_mismatches_and_denied_are_errors_not_rows() {
        let wrong_company = GetRec::new(
            200,
            r#"{"companyId":"co2","month":"2026-06","generationJobs":9}"#,
        );
        let port = http_get(wrong_company).with_context(usage_ctx());
        assert_eq!(
            run(port.get_executive_usage("2026-06")).expect_err("company mismatch"),
            AdminError::Unavailable("executive usage company mismatch".into())
        );
        let wrong_month = GetRec::new(
            200,
            r#"{"companyId":"co1","month":"2026-05","generationJobs":9}"#,
        );
        let port = http_get(wrong_month).with_context(usage_ctx());
        assert_eq!(
            run(port.get_executive_usage("2026-06")).expect_err("month mismatch"),
            AdminError::Unavailable("executive usage month mismatch".into())
        );
        let unbounded = GetRec::new(
            200,
            r#"{"companyId":"co1","month":"2026-06","generationJobs":1000000001}"#,
        );
        let port = http_get(unbounded).with_context(usage_ctx());
        assert!(run(port.get_executive_usage("2026-06")).is_err());
        let denied = GetRec::new(
            403,
            r#"{"error":{"code":"PLATFORM_USAGE_FORBIDDEN","message":"Platform billing permission required."}}"#,
        );
        let port = http_get(denied).with_context(usage_ctx());
        assert_eq!(
            run(port.get_executive_usage("2026-06")).expect_err("forbidden"),
            AdminError::Forbidden
        );
    }

    const OPS_BODY: &str = r#"{"data":{"provisioning":{"rows":[{"id":"prov-1","holdingId":"h004","slug":"northstar","displayName":"Northstar","writeBinding":"H004_DB","readBinding":"H004_READ_DB","filesBinding":"H004_FILES","status":"active","requestedBy":"u1","reason":"Onboard","error":null,"version":2,"requestedAt":1,"activatedAt":2,"updatedAt":3}],"availableSlots":[{"id":"h005","write":"H005_DB","read":"H005_READ_DB","files":"H005_FILES","beta":false,"internal":false}]},"operations":{"generatedAt":10,"actorRole":"platform_admin","controlHealth":[{"service":"jobs","heartbeatAt":9,"details":"workers running"}],"holdings":[{"id":"h004","slug":"northstar","displayName":"Northstar","status":"attention","pendingEvents":2,"deadLetterEvents":1,"claimedEvents":0,"oldestPendingAt":5,"jobHeartbeatAt":null,"error":null,"deadLetters":[{"id":"evt-1","eventType":"job.retry","aggregateId":"agg-1","aggregateVersion":3,"attempts":4,"lastError":"boom","deadLetterAt":6}],"migrations":{"track":"holding-write","applied":7,"pending":["0007_x"],"latestApplied":"0006_y","error":null}}],"totals":{"holdings":1,"pendingEvents":2,"deadLetterEvents":1,"claimedEvents":0}}}}"#;

    fn ops_provision_draft() -> ProvisionHoldingDraft {
        ProvisionHoldingDraft {
            holding_id: "h004".into(),
            slug: "northstar".into(),
            display_name: "Northstar".into(),
            write_binding: "H004_DB".into(),
            read_binding: "H004_READ_DB".into(),
            files_binding: "H004_FILES".into(),
            reason: "Reviewed onboarding and verified resource health.".into(),
        }
    }

    #[test]
    fn operations_workspace_reads_platform_route() {
        let rec = GetRec::new(200, OPS_BODY);
        let port = http_get(rec.clone());
        let got = run(port.get_operations_workspace()).expect("operations");
        assert_eq!(got.actor_role, "platform_admin");
        assert_eq!(got.provision_rows.len(), 1);
        assert_eq!(got.provision_rows[0].slug, "northstar");
        assert_eq!(got.slots.len(), 1);
        assert_eq!(got.slots[0].id, "h005");
        assert_eq!(got.holdings.len(), 1);
        assert_eq!(got.holdings[0].dead_letters[0].id, "evt-1");
        assert_eq!(got.holdings[0].dead_letters[0].attempts, 4);
        assert_eq!(got.holdings[0].migration_applied, 7);
        assert_eq!(got.holdings[0].oldest_pending_at, Some(5));
        assert_eq!(got.holdings[0].job_heartbeat_at, None);
        assert_eq!(got.control_health.len(), 1);
        assert_eq!(got.control_health[0].service, "jobs");
        assert_eq!(got.control_health[0].heartbeat_at, 9);
        assert_eq!(got.control_health[0].details, "workers running");
        assert_eq!(got.total_pending, 2);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/platform/operations"
        );
    }

    #[test]
    fn operations_workspace_mismatch_and_denied_are_errors() {
        let wrong = GetRec::new(
            200,
            &OPS_BODY.replace(r#""holdings":1"#, r#""holdings":9"#),
        );
        let port = http_get(wrong);
        assert!(run(port.get_operations_workspace()).is_err());
        for body in [
            OPS_BODY.replace(
                r#""controlHealth":[{"service":"jobs","heartbeatAt":9,"details":"workers running"}]"#,
                r#""controlHealth":[{"service":"jobs","heartbeatAt":9,"details":"workers running"},{"service":"jobs","heartbeatAt":8,"details":"duplicate"}]"#,
            ),
            OPS_BODY.replace(r#""heartbeatAt":9"#, r#""heartbeatAt":-1"#),
            OPS_BODY.replace(r#""oldestPendingAt":5"#, r#""oldestPendingAt":-1"#),
            OPS_BODY.replace(r#""jobHeartbeatAt":null"#, r#""jobHeartbeatAt":"soon""#),
        ] {
            let port = http_get(GetRec::new(200, &body));
            assert!(run(port.get_operations_workspace()).is_err(), "{body}");
        }
        let denied = GetRec::new(
            403,
            r#"{"error":{"code":"PLATFORM_OPERATIONS_FORBIDDEN","message":"A current Platform assignment is required."}}"#,
        );
        let port = http_get(denied);
        assert_eq!(
            run(port.get_operations_workspace()).expect_err("forbidden"),
            AdminError::Forbidden
        );
    }

    #[test]
    fn platform_provision_read_matches_exact_id() {
        let rec = GetRec::new(200, OPS_BODY);
        let port = http_get(rec.clone());
        let got = run(port.get_platform_provision("prov-1")).expect("platform provision");
        let got = got.expect("prov-1 must exist");
        assert_eq!(got.holding_id, "h004");
        assert_eq!(got.slug, "northstar");
        assert_eq!(got.status, "active");
        assert_eq!(got.version, 2);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/platform/operations"
        );
        let port = http_get(GetRec::new(200, OPS_BODY));
        assert_eq!(
            run(port.get_record(RecordKind::PlatformProvision, "prov-1"))
                .expect("platform provision detail"),
            Some(RecordDetail::PlatformProvision(PlatformProvisionRow {
                id: "prov-1".into(),
                holding_id: "h004".into(),
                slug: "northstar".into(),
                display_name: "Northstar".into(),
                status: "active".into(),
                version: 2,
                error: None,
            }))
        );
        let port = http_get(GetRec::new(200, OPS_BODY));
        assert_eq!(
            run(port.get_platform_provision("missing")).expect("missing provision"),
            None
        );
        let port = http_get(GetRec::new(200, OPS_BODY));
        assert_eq!(
            run(port.get_platform_provision("prov-1 ")).expect("inexact provision id"),
            None
        );
    }

    #[test]
    fn platform_provision_read_denied_is_forbidden() {
        let denied = GetRec::new(
            403,
            r#"{"error":{"code":"PLATFORM_OPERATIONS_FORBIDDEN","message":"A current Platform assignment is required."}}"#,
        );
        let port = http_get(denied);
        assert_eq!(
            run(port.get_platform_provision("prov-1")).expect_err("forbidden"),
            AdminError::Forbidden
        );
    }

    struct WrongPlatformProvision;

    impl AdminPort for WrongPlatformProvision {
        fn get_record<'a>(
            &'a self,
            _kind: RecordKind,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordDetail>> {
            Box::pin(async move {
                Ok(Some(RecordDetail::PlatformProvision(
                    PlatformProvisionRow {
                        id: "prov-2".into(),
                        holding_id: "h004".into(),
                        slug: "northstar".into(),
                        display_name: "Northstar".into(),
                        status: "active".into(),
                        version: 2,
                        error: None,
                    },
                )))
            })
        }
    }

    #[test]
    fn platform_provision_read_rejects_mismatched_id() {
        let port = WrongPlatformProvision;
        assert_eq!(
            run(port.get_platform_provision("prov-2"))
                .expect("matching platform provision id")
                .map(|row| row.id),
            Some("prov-2".to_owned())
        );
        assert_eq!(
            run(port.get_platform_provision("prov-1"))
                .expect_err("mismatched platform provision id must fail"),
            AdminError::Unavailable("platform provision id mismatch".into())
        );
    }

    #[test]
    fn provision_holding_posts_private_form_and_parses_result() {
        let body = r#"{"data":{"id":"prov-1","holdingId":"h004","slug":"northstar","displayName":"Northstar","status":"active","version":2,"activatedAt":9}}"#;
        let rec = Rec::posting(200, body);
        let port = http(rec.clone());
        let got = run(port.provision_holding(&ops_provision_draft(), "ops-provision-key-1"))
            .expect("provision");
        assert_eq!(got.holding_id, "h004");
        assert_eq!(got.status, "active");
        assert_eq!(got.activated_at, 9);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/platform/operations/provision"
        );
        assert!(calls[0].0.contains(r#""holdingId":"h004""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""writeBinding":"H004_DB""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""displayName":"Northstar""#), "{}", calls[0].0);
        assert!(calls[0].2.iter().any(|(name, value)| {
            name == "idempotency-key" && value == "ops-provision-key-1"
        }));
    }

    #[test]
    fn recover_and_migration_post_and_parse_results() {
        let recover_body = r#"{"data":{"eventId":"evt-1","holdingId":"h004","status":"queued","previousAttempts":4,"previousError":"boom","recoveredAt":9}}"#;
        let rec = Rec::posting(200, recover_body);
        let port = http(rec.clone());
        let draft = RecoverDeadLetterDraft {
            holding_id: "h004".into(),
            event_id: "evt-1".into(),
            expected_attempts: 4,
            expected_last_error: Some("boom".into()),
            reason: "Retry after fixing the worker".into(),
        };
        let got = run(port.recover_dead_letter(&draft, "ops-recover-key-1")).expect("recover");
        assert_eq!(got.status, "queued");
        assert_eq!(got.previous_attempts, 4);
        let calls = rec.calls();
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/platform/operations/recover"
        );
        assert!(calls[0].0.contains(r#""expectedAttempts":4"#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""expectedLastError":"boom""#), "{}", calls[0].0);
        let migration_body = r#"{"data":{"runId":"run-1","holdingId":"h004","track":"holding-write","status":"succeeded","appliedBefore":7,"appliedAfter":8,"pending":[],"finishedAt":9}}"#;
        let rec = Rec::posting(200, migration_body);
        let port = http(rec.clone());
        let draft = RunMigrationDraft {
            holding_id: "h004".into(),
            reason: "Apply reviewed write migrations".into(),
        };
        let got = run(port.run_holding_migration(&draft, "ops-migration-key-1")).expect("migrate");
        assert_eq!(got.status, "succeeded");
        assert_eq!(got.applied_after, 8);
        let calls = rec.calls();
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/platform/operations/migrate"
        );
        assert!(calls[0].0.contains(r#""track":"holding-write""#), "{}", calls[0].0);
    }

    #[test]
    fn migration_replay_only_succeeded_receipt_is_a_result() {
        let draft = RunMigrationDraft {
            holding_id: "h004".into(),
            reason: "Apply reviewed write migrations".into(),
        };
        for (status, fragment) in [
            ("running", "still in progress"),
            ("failed", "run failed"),
        ] {
            let body = format!(
                r#"{{"data":{{"runId":"run-1","holdingId":"h004","track":"holding-write","status":"{status}","appliedBefore":7,"appliedAfter":7,"pending":["0007_x"],"finishedAt":9}}}}"#
            );
            let rec = Rec::posting(200, &body);
            let port = http(rec.clone());
            let error = run(port.run_holding_migration(&draft, "ops-migration-key-1"))
                .expect_err("non-succeeded receipt must not replay as success");
            assert!(
                matches!(&error, AdminError::Conflict(message) if message.contains(fragment)),
                "{status}: {error:?}"
            );
            assert_eq!(rec.calls().len(), 1, "{status}");
        }
        let regressed = r#"{"data":{"runId":"run-1","holdingId":"h004","track":"holding-write","status":"succeeded","appliedBefore":8,"appliedAfter":7,"pending":[],"finishedAt":9}}"#;
        let rec = Rec::posting(200, regressed);
        let port = http(rec.clone());
        let error = run(port.run_holding_migration(&draft, "ops-migration-key-1"))
            .expect_err("regressed applied count must be rejected");
        assert!(
            matches!(&error, AdminError::Unavailable(message) if message.contains("mismatch")),
            "{error:?}"
        );
        let succeeded = r#"{"data":{"runId":"run-1","holdingId":"h004","track":"holding-write","status":"succeeded","appliedBefore":7,"appliedAfter":8,"pending":[],"finishedAt":9}}"#;
        let rec = Rec::posting(200, succeeded);
        let port = http(rec.clone());
        let first = run(port.run_holding_migration(&draft, "ops-migration-key-1")).expect("run");
        let replay = run(port.run_holding_migration(&draft, "ops-migration-key-1")).expect("replay");
        assert_eq!(first, replay);
        assert_eq!(first.run_id, "run-1");
        assert_eq!(rec.calls().len(), 2);
        assert!(
            rec.calls()
                .iter()
                .all(|(_, url, _)| url.ends_with("/operations/migrate"))
        );
    }

    #[test]
    fn operations_commands_reject_invalid_drafts_without_transport() {
        let rec = Rec::posting(200, "{}");
        let port = http(rec.clone());
        let mut bad_slug = ops_provision_draft();
        bad_slug.slug = "Northstar".into();
        assert!(run(port.provision_holding(&bad_slug, "ops-provision-key-1")).is_err());
        let mut short_reason = ops_provision_draft();
        short_reason.reason = "too short".into();
        assert!(run(port.provision_holding(&short_reason, "ops-provision-key-1")).is_err());
        let bad_recover = RecoverDeadLetterDraft {
            holding_id: "h004".into(),
            event_id: "evt-1".into(),
            expected_attempts: 0,
            expected_last_error: None,
            reason: "Retry after fixing the worker".into(),
        };
        assert!(run(port.recover_dead_letter(&bad_recover, "ops-recover-key-1")).is_err());
        let bad_migration = RunMigrationDraft {
            holding_id: "H004".into(),
            reason: "Apply reviewed write migrations".into(),
        };
        assert!(run(port.run_holding_migration(&bad_migration, "ops-migration-key-1")).is_err());
        assert!(rec.calls().is_empty());
    }

    fn commercial_draft() -> CommercialPackageBatchDraft {
        CommercialPackageBatchDraft {
            company_id: "company-1".into(),
            expected_revision: TOKEN.into(),
            changes: vec![CommercialPackageChange {
                expected_version: 2,
                grant: CommercialPackageGrant {
                    company_id: "company-1".into(),
                    package_id: "service".into(),
                    package_version: 1,
                    state: "active".into(),
                    starts_at: 100,
                    ends_at: None,
                    version: 3,
                    reason: "Reviewed company package change".into(),
                    evidence: "Signed company order".into(),
                },
            }],
        }
    }

    fn commercial_grant_json(state: &str) -> String {
        format!(
            "{{\"companyId\":\"company-1\",\"packageId\":\"service\",\"packageVersion\":1,\"state\":\"{state}\",\"startsAt\":100,\"endsAt\":null,\"version\":3,\"reason\":\"Reviewed company package change\",\"evidence\":\"Signed company order\"}}"
        )
    }

    #[test]
    fn commercial_preview_posts_scoped_and_parses_compare() {
        let before: Value =
            serde_json::from_str(&commercial_grant_json("draining")).expect("before grant");
        let after: Value =
            serde_json::from_str(&commercial_grant_json("active")).expect("after grant");
        let changes = serde_json::json!([{"expectedVersion": 2, "grant": after}]);
        let body = serde_json::json!({
            "data": {
                "comparison": {"companyId": "company-1", "expectedRevision": TOKEN, "changes": changes, "before": [before], "after": [after]},
                "request": {"companyId": "company-1", "expectedRevision": TOKEN, "idempotencyKey": "commercial-preview-1", "changes": changes},
                "review": {"token": "review-token-1", "expiresAt": 900}
            }
        })
        .to_string();
        let rec = Rec::posting(200, &body);
        let port = http(rec.clone());
        let got = run(port.preview_commercial_packages(
            "h001",
            &commercial_draft(),
            "commercial-preview-1",
        ))
        .expect("commercial preview");
        assert_eq!(got.company_id, "company-1");
        assert_eq!(got.expected_revision, TOKEN);
        assert_eq!(got.before[0].state, "draining");
        assert_eq!(got.after[0].state, "active");
        assert_eq!(got.review_token, "review-token-1");
        assert_eq!(got.review_expires_at, 900);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/platform/commercial/packages/preview"
        );
        assert!(calls[0].0.contains(r#""holdingId":"h001""#), "{}", calls[0].0);
        assert!(
            calls[0].0.contains(r#""idempotencyKey":"commercial-preview-1""#),
            "{}",
            calls[0].0
        );
        assert!(!calls[0].0.contains("/apply"), "{}", calls[0].0);
    }

    #[test]
    fn commercial_preview_rejects_mismatched_echo_and_after() {
        let before: Value =
            serde_json::from_str(&commercial_grant_json("draining")).expect("before grant");
        let after: Value =
            serde_json::from_str(&commercial_grant_json("active")).expect("after grant");
        let changes = serde_json::json!([{"expectedVersion": 2, "grant": after}]);
        let body = |key: &str, after: &Value| {
            serde_json::json!({
                "data": {
                    "comparison": {"companyId": "company-1", "expectedRevision": TOKEN, "changes": changes, "before": [before], "after": [after]},
                    "request": {"companyId": "company-1", "expectedRevision": TOKEN, "idempotencyKey": key, "changes": changes},
                    "review": {"token": "review-token-1", "expiresAt": 900}
                }
            })
            .to_string()
        };
        let mismatch =
            AdminError::Unavailable("commercial packages preview scope mismatch".into());
        let port = http(Rec::posting(200, &body("commercial-preview-1", &after)));
        assert!(
            run(port.preview_commercial_packages(
                "h001",
                &commercial_draft(),
                "commercial-preview-1",
            ))
            .is_ok()
        );
        let port = http(Rec::posting(200, &body("commercial-preview-x", &after)));
        assert_eq!(
            run(port.preview_commercial_packages(
                "h001",
                &commercial_draft(),
                "commercial-preview-1",
            ))
            .expect_err("foreign idempotency echo"),
            mismatch
        );
        let mut stale = after.clone();
        stale["version"] = serde_json::json!(4);
        let port = http(Rec::posting(200, &body("commercial-preview-1", &stale)));
        assert_eq!(
            run(port.preview_commercial_packages(
                "h001",
                &commercial_draft(),
                "commercial-preview-1",
            ))
            .expect_err("stale after"),
            mismatch
        );
    }

    #[test]
    fn commercial_read_parses_scoped_overview() {
        let grant = commercial_grant_json("active");
        let body = format!(
            "{{\"data\":{{\"companyId\":\"company-1\",\"revision\":\"{TOKEN}\",\"grants\":[{grant}],\"history\":[],\"packages\":[{{\"id\":\"service\",\"version\":1,\"productId\":\"field_service\",\"kind\":\"base\",\"visibleCapabilities\":[\"service.read\"],\"includedCapabilities\":[],\"dependencies\":[]}}],\"billingMode\":\"sandbox\",\"observedAt\":42}}}}"
        );
        let port = HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            EvidenceRec {
                reply: (200, body),
            },
        );
        let got = run(port.get_commercial_packages("h001", "company-1")).expect("commercial read");
        assert_eq!(got.company_id, "company-1");
        assert_eq!(got.revision, TOKEN);
        assert_eq!(got.grants.len(), 1);
        assert_eq!(got.packages[0].id, "service");
        assert_eq!(got.billing_mode, "sandbox");
        assert_eq!(got.observed_at, 42);
    }

    #[test]
    fn commercial_companies_reads_scoped_list_and_selects_company() {
        let body = "{\"data\":{\"companies\":[{\"id\":\"company-1\",\"slug\":\"acme-ops\",\"name\":\"Acme Ops\",\"holdingId\":\"h001\",\"holding\":\"Acme\"},{\"id\":\"company-2\",\"slug\":\"north-ops\",\"name\":\"North Ops\",\"holdingId\":\"h002\",\"holding\":\"North\"}],\"canApply\":true}}";
        let rec = OrgRec::new(body);
        let port = HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            OrgRec {
                calls: rec.calls.clone(),
                body: rec.body.clone(),
            },
        );
        let got = run(port.get_commercial_companies()).expect("commercial companies read");
        assert!(got.can_apply);
        assert_eq!(got.companies.len(), 2);
        assert_eq!(got.companies[1].holding_id, "h002");
        assert_eq!(got.companies[1].holding, "North");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "http://127.0.0.1:4100/api/v1/platform/commercial"
        );
        assert_eq!(
            selected_commercial_company(&got, Some("h002"), Some("company-2"))
                .expect("scoped company")
                .id,
            "company-2"
        );
        assert_eq!(
            selected_commercial_company(&got, Some("h002"), None)
                .expect("holding company")
                .id,
            "company-2"
        );
        assert_eq!(
            selected_commercial_company(&got, None, Some("missing"))
                .expect("fallback company")
                .id,
            "company-1"
        );
        let empty = commercial_companies_of(&serde_json::json!({
            "companies": [],
            "canApply": false,
        }))
        .expect("empty companies");
        assert!(empty.companies.is_empty());
        assert!(!empty.can_apply);
        assert!(selected_commercial_company(&empty, None, None).is_none());
        let duplicate = serde_json::json!({
            "companies": [
                {"id":"company-1","slug":"acme-ops","name":"Acme Ops","holdingId":"h001","holding":"Acme"},
                {"id":"company-1","slug":"acme-ops","name":"Acme Ops","holdingId":"h001","holding":"Acme"},
            ],
            "canApply": true,
        });
        assert_eq!(
            commercial_companies_of(&duplicate).expect_err("duplicate company"),
            AdminError::Unavailable("malformed commercial companies".into())
        );
        let denied_rec = OrgRec::new(body);
        let denied = HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            OrgRec {
                calls: denied_rec.calls.clone(),
                body: denied_rec.body.clone(),
            },
        )
        .with_context(record_ctx());
        assert_eq!(
            run(denied.get_commercial_companies()).expect_err("holding companies denied"),
            AdminError::Forbidden
        );
        assert!(denied_rec.calls().is_empty());
    }

    #[test]
    fn commercial_port_denies_holding_context_without_transport() {
        let rec = Rec::posting(200, "{}");
        let port = http(rec.clone()).with_context(record_ctx());
        assert_eq!(
            run(port.get_commercial_packages("h001", "company-1")).expect_err("holding read denied"),
            AdminError::Forbidden
        );
        assert_eq!(
            run(port.preview_commercial_packages(
                "h001",
                &commercial_draft(),
                "commercial-preview-2",
            ))
            .expect_err("holding preview denied"),
            AdminError::Forbidden
        );
        assert!(rec.calls().is_empty());
        let rec = Rec::posting(200, "{}");
        let port = http(rec.clone());
        let mut bad = commercial_draft();
        bad.changes[0].grant.reason = "no".into();
        assert!(run(port.preview_commercial_packages(
            "h001",
            &bad,
            "commercial-preview-3",
        ))
        .is_err());
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn usage_inputs_match_server_bounds() {
        assert!(usage_company_ok("company-001"));
        assert!(usage_company_ok("h001:company"));
        assert!(!usage_company_ok(""));
        assert!(!usage_company_ok("x'. DROP"));
        assert!(usage_month_ok("2026-01"));
        assert!(usage_month_ok("2026-12"));
        assert!(!usage_month_ok("2026-13"));
        assert!(!usage_month_ok("0000-01"));
    }

    struct EvidenceRec {
        reply: (u16, String),
    }

    impl Transport for EvidenceRec {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used by evidence records".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by evidence records".to_owned())
        }
    }

    fn record_ctx() -> Context {
        Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
    }

    fn evidence_record_port(body: String) -> HttpAdminPort<EvidenceRec> {
        HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            EvidenceRec { reply: (200, body) },
        )
        .with_context(record_ctx())
    }

    #[test]
    fn evidence_record_rejects_foreign_company() {
        let mismatch =
            AdminError::Unavailable("company mismatch in Agent evidence response".into());
        let foreign_invocation = format!(
            "{{\"data\":{{\"kind\":\"invocation\",\"record\":{{\"id\":\"ai-1\",\"session_id\":\"s-1\",\"turn_id\":\"t-1\",\"company_id\":\"co2\",\"user_id\":\"u1\",\"agent_version_id\":\"v1\",\"question_digest\":\"{TOKEN}\",\"sources_digest\":\"{TOKEN}\",\"outcome\":\"succeeded\",\"input_tokens\":120,\"output_tokens\":45,\"error\":null,\"created_at\":1730000000000}}}},\"context\":{{}}}}"
        );
        let port = evidence_record_port(foreign_invocation);
        assert_eq!(
            run(port.get_invocation("ai-1")).expect_err("foreign invocation must fail"),
            mismatch
        );
        let foreign_session = "{\"data\":{\"kind\":\"session\",\"record\":{\"id\":\"s-1\",\"company_id\":\"co2\",\"user_id\":\"u1\",\"assignment_id\":\"asg1\",\"conversation_key\":\"conv-1\",\"generation\":2,\"created_at\":1730000000000,\"status\":\"active\",\"expires_at\":1730003600000,\"legal_hold\":false,\"hold_reason\":null,\"version\":3,\"last_used_at\":1730001000000,\"updated_at\":1730001000000,\"effective_status\":\"active\"}},\"context\":{}}".to_owned();
        let port = evidence_record_port(foreign_session);
        assert_eq!(
            run(port.get_session("s-1")).expect_err("foreign session must fail"),
            AdminError::Unavailable("company mismatch in Agent evidence response".into())
        );
        let local_invocation = format!(
            "{{\"data\":{{\"kind\":\"invocation\",\"record\":{{\"id\":\"ai-1\",\"session_id\":\"s-1\",\"turn_id\":\"t-1\",\"company_id\":\"co1\",\"user_id\":\"u1\",\"agent_version_id\":\"v1\",\"question_digest\":\"{TOKEN}\",\"sources_digest\":\"{TOKEN}\",\"outcome\":\"succeeded\",\"input_tokens\":120,\"output_tokens\":45,\"error\":null,\"created_at\":1730000000000}}}},\"context\":{{}}}}"
        );
        let port = evidence_record_port(local_invocation);
        assert!(run(port.get_invocation("ai-1"))
            .expect("local invocation")
            .is_some());
    }

    struct FixedEvidenceRecord;

    impl AdminPort for FixedEvidenceRecord {
        fn get_record<'a>(
            &'a self,
            kind: RecordKind,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordDetail>> {
            Box::pin(async move {
                Ok(Some(match kind {
                    RecordKind::AgentSession => RecordDetail::Session(Session {
                        id: "s-1".into(),
                        company_id: "co1".into(),
                        user_id: "u1".into(),
                        assignment_id: "asg1".into(),
                        conversation_key: "conv-1".into(),
                        generation: 2,
                        created_at: 1730000000000,
                        status: "active".into(),
                        expires_at: 1730003600000,
                        legal_hold: false,
                        hold_reason: None,
                        version: 3,
                        last_used_at: 1730001000000,
                        updated_at: 1730001000000,
                        effective_status: "active".into(),
                    }),
                    _ => RecordDetail::Invocation(Invocation {
                        id: "ai-1".into(),
                        session_id: "s-1".into(),
                        turn_id: "t-1".into(),
                        company_id: "co1".into(),
                        user_id: "u1".into(),
                        agent_version_id: Some("v1".into()),
                        question_digest: TOKEN.into(),
                        sources_digest: TOKEN.into(),
                        outcome: "succeeded".into(),
                        input_tokens: Some(120),
                        output_tokens: Some(45),
                        error: None,
                        created_at: 1730000000000,
                    }),
                }))
            })
        }
    }

    #[test]
    fn evidence_typed_reads_reject_mismatched_id() {
        let port = FixedEvidenceRecord;
        assert_eq!(
            run(port.get_invocation("ai-1"))
                .expect("matching invocation id")
                .map(|row| row.id),
            Some("ai-1".to_owned())
        );
        assert_eq!(
            run(port.get_invocation("ai-2"))
                .expect_err("mismatched invocation id must fail"),
            AdminError::Unavailable("invocation id mismatch".into())
        );
        assert_eq!(
            run(port.get_session("s-1"))
                .expect("matching session id")
                .map(|row| row.id),
            Some("s-1".to_owned())
        );
        assert_eq!(
            run(port.get_session("s-2")).expect_err("mismatched session id must fail"),
            AdminError::Unavailable("session id mismatch".into())
        );
        assert_eq!(
            run(port.get_session("")).expect_err("empty session id must fail"),
            AdminError::Invalid("record id is required".into())
        );
    }

    struct FixedPoolRecord;

    impl AdminPort for FixedPoolRecord {
        fn get_record<'a>(
            &'a self,
            kind: RecordKind,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordDetail>> {
            Box::pin(async move {
                Ok(match kind {
                    RecordKind::AgentPool => Some(RecordDetail::Pool(Pool {
                        id: "pool-1".into(),
                        company_id: "co1".into(),
                        name: "Pool".into(),
                        status: "active".into(),
                        created_by: "u1".into(),
                        version: 1,
                        created_at: 1,
                        updated_at: 1,
                    })),
                    _ => None,
                })
            })
        }
    }

    #[test]
    fn pool_typed_read_rejects_mismatched_id() {
        let port = FixedPoolRecord;
        assert_eq!(
            run(port.get_pool("pool-1"))
                .expect("matching pool id")
                .map(|row| row.id),
            Some("pool-1".to_owned())
        );
        assert_eq!(
            run(port.get_pool("pool-2")).expect_err("mismatched pool id must fail"),
            AdminError::Unavailable("pool id mismatch".into())
        );
        assert_eq!(
            run(port.get_pool("")).expect_err("empty pool id must fail"),
            AdminError::Invalid("record id is required".into())
        );
    }

    struct OrgRec {
        calls: std::sync::Arc<Mutex<Vec<(String, Vec<(String, String)>)>>>,
        body: String,
    }

    impl OrgRec {
        fn new(body: &str) -> Self {
            Self {
                calls: std::sync::Arc::new(Mutex::new(Vec::new())),
                body: body.to_owned(),
            }
        }

        fn calls(&self) -> Vec<(String, Vec<(String, String)>)> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl Transport for OrgRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .expect("calls")
                .push((url.to_owned(), headers.to_vec()));
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used by technology organization".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by technology organization".to_owned())
        }
    }

    fn org_body(person_company: &str, position_company: &str, actor: &str) -> String {
        format!(
            "{{\"data\":{{\"positions\":[{{\"id\":\"pos-1\",\"company_id\":\"{position_company}\",\"branch_id\":null,\"department_id\":null,\"title\":\"Clerk\",\"level_id\":\"lvl-6\",\"level_number\":6,\"reports_to_position_id\":null,\"is_ceo\":0,\"roster_required\":1,\"active\":1,\"version\":3}}],\"people\":[{{\"person_id\":\"person-1\",\"user_id\":\"u-1\",\"legal_name\":\"Ada Lovelace\",\"email\":null,\"engagement_id\":\"eng-1\",\"engagement_version\":1,\"person_version\":2,\"company_id\":\"{person_company}\",\"branch_id\":null,\"department_id\":null,\"position_id\":\"pos-1\",\"manager_person_id\":null,\"level_id\":\"lvl-6\",\"level_number\":6,\"level_name\":\"Staff\",\"status\":\"active\",\"person_status\":\"active\",\"start_date\":\"2026-01-05\",\"end_date\":null,\"job_title\":\"Clerk\",\"issues\":[]}}],\"nodes\":[{{\"id\":\"co1\",\"kind\":\"company\",\"slug\":\"acme-co\",\"display_name\":\"Acme Co\",\"branch_id\":null,\"status\":\"active\",\"hierarchy_revision\":1}}],\"levels\":[{{\"id\":\"lvl-6\",\"name\":\"Staff\",\"level_number\":6}}],\"canManage\":true,\"canMovePeople\":false,\"actorId\":\"{actor}\"}}}}"
        )
    }

    fn org_port(body: String) -> (HttpAdminPort<OrgRec>, OrgRec) {
        let rec = OrgRec::new(&body);
        let port = HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            OrgRec {
                calls: rec.calls.clone(),
                body,
            },
        )
        .with_context(record_ctx())
        .with_context_user("u-1");
        (port, rec)
    }

    #[test]
    fn technology_organization_read_validates_requested_org() {
        let (port, rec) = org_port(org_body("co1", "co1", "u-1"));
        let got = run(port.get_technology_organization()).expect("technology organization");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.actor_id, "u-1");
        assert!(got.can_manage);
        assert!(!got.can_move_people);
        assert_eq!(got.people.len(), 1);
        assert_eq!(got.people[0].person_id, "person-1");
        assert_eq!(got.people[0].company_id, "co1");
        assert_eq!(got.positions.len(), 1);
        assert_eq!(got.positions[0].id, "pos-1");
        assert_eq!(got.nodes.len(), 1);
        assert_eq!(got.levels.len(), 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "http://127.0.0.1:4100/api/v1/holdings/acme/people/access"
        );
        assert!(calls[0]
            .1
            .iter()
            .any(|(name, value)| name.as_str() == "x-erpx-context-company" && value.as_str() == "co1"));
        assert!(calls[0]
            .1
            .iter()
            .any(|(name, value)| name.as_str() == "x-erpx-context-user" && value.as_str() == "u-1"));
    }

    #[test]
    fn company_record_binds_tenant_section_and_directory_permission() {
        let (port, _) = org_port(org_body("co1", "co1", "u-1"));
        let mut workspace =
            run(port.get_technology_organization()).expect("technology organization");
        let read = Access {
            iam_read: true,
            ..Access::none()
        };
        let got = company_record(&workspace, &read, "co1", None).expect("default section");
        assert_eq!(got.id, "co1");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.display_name, "Acme Co");
        assert_eq!(got.section, CompanySection::Policies);
        let got = company_record(&workspace, &read, "co1", Some("delivery"))
            .expect("delivery section");
        assert_eq!(got.section.screen_section(), "operations");
        assert!(company_record(&workspace, &read, "co1", Some("directory")).is_ok());
        workspace.nodes[0].display_name = "Changed".into();
        assert_eq!(got.display_name, "Acme Co");
        assert_eq!(
            company_record(&workspace, &Access::none(), "co1", Some("directory"))
                .expect_err("directory without iam.read must fail"),
            AdminError::Forbidden
        );
        assert_eq!(
            company_record(&workspace, &read, "co2", None)
                .expect_err("foreign company must fail"),
            AdminError::NotFound
        );
        assert_eq!(
            company_record(&workspace, &Access::none(), "co2", Some("directory"))
                .expect_err("foreign company must fail before directory permission"),
            AdminError::NotFound
        );
        assert_eq!(
            company_record(&workspace, &read, "co1", Some("unknown"))
                .expect_err("unknown section must fail"),
            AdminError::NotFound
        );
        workspace.nodes[0].kind = "branch".into();
        assert_eq!(
            company_record(&workspace, &read, "co1", None)
                .expect_err("non-company node must fail"),
            AdminError::NotFound
        );
    }

    #[test]
    fn branch_record_binds_tenant_section_and_directory_permission() {
        let (port, _) = org_port(org_body("co1", "co1", "u-1"));
        let mut workspace =
            run(port.get_technology_organization()).expect("technology organization");
        workspace.nodes.push(TechnologyOrganizationNode {
            id: "br1".into(),
            kind: "branch".into(),
            slug: "bangkok".into(),
            display_name: "Bangkok".into(),
            branch_id: None,
            status: "active".into(),
            hierarchy_revision: 2,
        });
        let read = Access {
            iam_read: true,
            ..Access::none()
        };
        let got = branch_record(&workspace, &read, "br1", None).expect("default section");
        assert_eq!(got.id, "br1");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.slug, "bangkok");
        assert_eq!(got.display_name, "Bangkok");
        assert_eq!(got.status, "active");
        assert_eq!(got.hierarchy_revision, 2);
        assert_eq!(got.section, CompanySection::Policies);
        let got = branch_record(&workspace, &read, "br1", Some("delivery")).expect("delivery section");
        assert_eq!(got.section.screen_section(), "operations");
        assert!(branch_record(&workspace, &read, "br1", Some("directory")).is_ok());
        workspace.nodes[1].display_name = "Changed".into();
        assert_eq!(got.display_name, "Bangkok");
        assert_eq!(
            branch_record(&workspace, &Access::none(), "br1", Some("directory"))
                .expect_err("directory without iam.read must fail"),
            AdminError::Forbidden
        );
        assert_eq!(
            branch_record(&workspace, &read, "missing", None)
                .expect_err("unknown branch must fail"),
            AdminError::NotFound
        );
        assert_eq!(
            branch_record(&workspace, &read, "", None)
                .expect_err("empty branch id must fail"),
            AdminError::NotFound
        );
        assert_eq!(
            branch_record(&workspace, &read, "co1", None)
                .expect_err("company node must fail as branch"),
            AdminError::NotFound
        );
        assert_eq!(
            branch_record(&workspace, &read, "br1", Some("unknown"))
                .expect_err("unknown section must fail"),
            AdminError::NotFound
        );
        workspace.nodes[1].kind = "department".into();
        assert_eq!(
            branch_record(&workspace, &read, "br1", None)
                .expect_err("non-branch node must fail"),
            AdminError::NotFound
        );
    }

    #[test]
    fn unassigned_record_binds_tenant_section_and_unassigned_person() {
        let unassigned_body = || {
            org_body("co1", "co1", "u-1").replacen("\"position_id\":\"pos-1\"", "\"position_id\":null", 1)
        };
        let load = |body: String| {
            let (port, _) = org_port(body);
            run(port.get_technology_organization()).expect("technology organization")
        };
        let mut workspace = load(unassigned_body());
        let got = unassigned_record(&workspace, &Access::none(), "person-1", None)
            .expect("default section");
        assert_eq!(got.person.person_id, "person-1");
        assert_eq!(got.person.company_id, "co1");
        assert_eq!(got.person.engagement_id, "eng-1");
        assert_eq!(got.section, CompanySection::Policies);
        workspace.people[0].legal_name = "Changed".into();
        assert_eq!(got.person.legal_name, "Ada Lovelace");
        let got = unassigned_record(&workspace, &Access::none(), "person-1", Some("delivery"))
            .expect("delivery section");
        assert_eq!(got.section.screen_section(), "operations");
        let read = Access {
            iam_read: true,
            ..Access::none()
        };
        assert!(unassigned_record(&workspace, &read, "person-1", Some("directory")).is_ok());
        assert_eq!(
            unassigned_record(&workspace, &Access::none(), "person-1", Some("directory"))
                .expect_err("directory without iam.read must fail"),
            AdminError::Forbidden
        );
        assert_eq!(
            unassigned_record(&workspace, &read, "person-1", Some("unknown"))
                .expect_err("unknown section must fail"),
            AdminError::NotFound
        );
        assert_eq!(
            unassigned_record(&workspace, &read, "missing", None)
                .expect_err("missing person must fail"),
            AdminError::NotFound
        );
        assert_eq!(
            unassigned_record(&workspace, &read, "", None)
                .expect_err("empty person id must fail"),
            AdminError::NotFound
        );
        workspace.people[0].company_id = "co2".into();
        assert_eq!(
            unassigned_record(&workspace, &Access::none(), "person-1", Some("directory"))
                .expect_err("foreign company must fail before directory permission"),
            AdminError::NotFound
        );
        let assigned = load(org_body("co1", "co1", "u-1"));
        assert_eq!(
            unassigned_record(&assigned, &read, "person-1", None)
                .expect_err("person with active position must fail"),
            AdminError::NotFound
        );
        let inactive = load(
            unassigned_body()
                .replacen("\"position_id\":null", "\"position_id\":\"pos-1\"", 1)
                .replacen("\"active\":1", "\"active\":0", 1),
        );
        assert!(unassigned_record(&inactive, &read, "person-1", None).is_ok());
        let ended = load(
            unassigned_body().replacen("\"status\":\"active\"", "\"status\":\"ended\"", 1),
        );
        assert_eq!(
            unassigned_record(&ended, &read, "person-1", None)
                .expect_err("ended person must fail"),
            AdminError::NotFound
        );
        let second_person = "{\"person_id\":\"person-1\",\"user_id\":\"u-1\",\"legal_name\":\"Ada Lovelace\",\"email\":null,\"engagement_id\":\"eng-2\",\"engagement_version\":1,\"person_version\":2,\"company_id\":\"co1\",\"branch_id\":null,\"department_id\":null,\"position_id\":null,\"manager_person_id\":null,\"level_id\":\"lvl-6\",\"level_number\":6,\"level_name\":\"Staff\",\"status\":\"active\",\"person_status\":\"active\",\"start_date\":\"2026-01-05\",\"end_date\":null,\"job_title\":\"Clerk\",\"issues\":[]}";
        let two_engagements = load(
            unassigned_body().replacen(
                "],\"nodes\"",
                &format!(",{}],\"nodes\"", second_person),
                1,
            ),
        );
        assert_eq!(
            unassigned_record(&two_engagements, &read, "person-1", None)
                .expect_err("multiple unassigned engagements must fail"),
            AdminError::Unavailable("multiple engagements for person".into())
        );
    }

    #[test]
    fn person_record_binds_tenant_section_and_person() {
        let load = |body: String| {
            let (port, _) = org_port(body);
            run(port.get_technology_organization()).expect("technology organization")
        };
        let mut workspace = load(org_body("co1", "co1", "u-1"));
        let got = person_record(&workspace, &Access::none(), "person-1", None)
            .expect("default section");
        assert_eq!(got.person.person_id, "person-1");
        assert_eq!(got.person.company_id, "co1");
        assert_eq!(got.person.engagement_id, "eng-1");
        assert_eq!(got.section, CompanySection::Policies);
        workspace.people[0].legal_name = "Changed".into();
        assert_eq!(got.person.legal_name, "Ada Lovelace");
        let got = person_record(&workspace, &Access::none(), "person-1", Some("delivery"))
            .expect("delivery section");
        assert_eq!(got.section.screen_section(), "operations");
        let read = Access {
            iam_read: true,
            ..Access::none()
        };
        assert!(person_record(&workspace, &read, "person-1", Some("directory")).is_ok());
        assert_eq!(
            person_record(&workspace, &Access::none(), "person-1", Some("directory"))
                .expect_err("directory without iam.read must fail"),
            AdminError::Forbidden
        );
        assert_eq!(
            person_record(&workspace, &read, "person-1", Some("unknown"))
                .expect_err("unknown section must fail"),
            AdminError::NotFound
        );
        assert_eq!(
            person_record(&workspace, &read, "missing", None)
                .expect_err("missing person must fail"),
            AdminError::NotFound
        );
        assert_eq!(
            person_record(&workspace, &read, "", None)
                .expect_err("empty person id must fail"),
            AdminError::NotFound
        );
        workspace.people[0].company_id = "co2".into();
        assert_eq!(
            person_record(&workspace, &Access::none(), "person-1", Some("directory"))
                .expect_err("foreign company must fail before directory permission"),
            AdminError::NotFound
        );
        let mut two_engagements = load(org_body("co1", "co1", "u-1"));
        let mut second = two_engagements.people[0].clone();
        second.engagement_id = "eng-2".into();
        two_engagements.people.push(second);
        assert_eq!(
            person_record(&two_engagements, &read, "person-1", None)
                .expect_err("multiple engagements must fail"),
            AdminError::Unavailable("multiple engagements for person".into())
        );
    }

    #[test]
    fn organization_index_record_binds_tenant_and_directory_scope() {
        let (port, _) = org_port(org_body("co1", "co1", "u-1"));
        let mut workspace =
            run(port.get_technology_organization()).expect("technology organization");
        let read = Access {
            iam_read: true,
            scope_kind: Some("holding".into()),
            ..Access::none()
        };
        let got = organization_index_record(&workspace, &read, "co1").expect("org index");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.actor_id, "u-1");
        assert!(got.can_manage);
        assert!(!got.can_move_people);
        assert!(got.can_read_directory);
        assert_eq!(got.engagement_ids, vec!["eng-1".to_owned()]);
        assert_eq!(got.position_ids, vec!["pos-1".to_owned()]);
        assert_eq!(got.node_ids, vec!["co1".to_owned()]);
        assert_eq!(got.level_ids, vec!["lvl-6".to_owned()]);
        workspace.people[0].engagement_id = "changed".into();
        assert_eq!(got.engagement_ids, vec!["eng-1".to_owned()]);
        let got_none =
            organization_index_record(&workspace, &Access::none(), "co1").expect("org index");
        assert!(!got_none.can_read_directory);
        assert_eq!(
            organization_index_record(&workspace, &read, "co2").expect_err("foreign company"),
            AdminError::NotFound
        );
        assert_eq!(
            organization_index_record(&workspace, &read, "").expect_err("empty company"),
            AdminError::NotFound
        );
        workspace.people.clear();
        workspace.positions[0].company_id = "co2".into();
        assert_eq!(
            organization_index_record(&workspace, &read, "co1").expect_err("foreign row"),
            AdminError::Unavailable("company mismatch in technology organization".into())
        );
    }

    fn index_iam_workspace(scope_kind: &str) -> IamWorkspace {
        let assignment = |id: &str, company_id: &str| IamAssignment {
            id: id.into(),
            user_id: "u1".into(),
            role: "employee".into(),
            company_id: company_id.into(),
            branch_id: None,
            valid_from: 0,
            valid_until: 1,
            revoked_at: None,
            version: 1,
            scope_kind: "holding".into(),
            scope_node_id: None,
            source: "manual".into(),
            active: true,
        };
        IamWorkspace {
            assignments: vec![assignment("a1", "co1"), assignment("a2", "co1")],
            roles: vec![IamRole {
                id: "employee".into(),
                name: "Employee".into(),
                status: "active".into(),
                revision: 1,
            }],
            groups: Vec::new(),
            evaluated_at: 0,
            current_assignment_id: "a1".into(),
            current_user_id: "u1".into(),
            scope_kind: scope_kind.into(),
            scope_node_id: None,
        }
    }

    #[test]
    fn directory_index_record_binds_tenant_and_directory_permission() {
        let mut workspace = index_iam_workspace("holding");
        let read = Access {
            iam_read: true,
            ..Access::none()
        };
        let got = directory_index_record(&workspace, &read).expect("directory index");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.scope_kind, "holding");
        assert_eq!(got.sections, DirectorySection::all().to_vec());
        assert_eq!(got.assignment_ids, vec!["a1".to_owned(), "a2".to_owned()]);
        assert_eq!(got.role_ids, vec!["employee".to_owned()]);
        workspace.assignments[0].id = "changed".into();
        assert_eq!(got.assignment_ids, vec!["a1".to_owned(), "a2".to_owned()]);
        let mut branched = index_iam_workspace("holding");
        assert_eq!(
            directory_index_record(&branched, &Access::none()).expect_err("no iam.read"),
            AdminError::Forbidden
        );
        branched.scope_kind = "branch".into();
        assert_eq!(
            directory_index_record(&branched, &read).expect_err("branch scope"),
            AdminError::Forbidden
        );
        let mut mixed = index_iam_workspace("holding");
        mixed.assignments[1].company_id = "co2".into();
        assert_eq!(
            directory_index_record(&mixed, &Access::none()).expect_err("mixed tenant"),
            AdminError::Unavailable("company mismatch in iam assignment workspace".into())
        );
        let mut empty = index_iam_workspace("holding");
        empty.assignments.clear();
        assert_eq!(
            directory_index_record(&empty, &read).expect_err("empty workspace"),
            AdminError::Unavailable("company mismatch in iam assignment workspace".into())
        );
        for section in DirectorySection::all() {
            assert_eq!(DirectorySection::parse(section.as_str()), Some(section));
        }
        assert_eq!(DirectorySection::parse("unknown"), None);
    }

    #[test]
    fn resources_index_record_binds_tenant_and_read_permission() {
        let mut workspace = index_iam_workspace("holding");
        let read = Access {
            iam_read: true,
            ..Access::none()
        };
        let got = resources_index_record(&workspace, &read).expect("resources index");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.scope_kind, "holding");
        assert_eq!(got.sections, ResourcesSection::all().to_vec());
        assert_eq!(got.assignment_ids, vec!["a1".to_owned(), "a2".to_owned()]);
        assert_eq!(got.role_ids, vec!["employee".to_owned()]);
        workspace.assignments[0].id = "changed".into();
        assert_eq!(got.assignment_ids, vec!["a1".to_owned(), "a2".to_owned()]);
        assert_eq!(
            resources_index_record(&workspace, &Access::none()).expect_err("no iam.read"),
            AdminError::Forbidden
        );
        let branched = index_iam_workspace("branch");
        assert!(resources_index_record(&branched, &read).is_ok());
        let mut mixed = index_iam_workspace("holding");
        mixed.assignments[1].company_id = "co2".into();
        assert_eq!(
            resources_index_record(&mixed, &Access::none()).expect_err("mixed tenant"),
            AdminError::Unavailable("company mismatch in iam assignment workspace".into())
        );
        for section in ResourcesSection::all() {
            assert_eq!(ResourcesSection::parse(section.as_str()), Some(section));
        }
        assert_eq!(ResourcesSection::parse("unknown"), None);
    }

    #[test]
    fn technology_organization_rejects_cross_company_and_stale_actor() {
        let mismatch =
            AdminError::Unavailable("company mismatch in technology organization".into());
        let (port, _) = org_port(org_body("co2", "co1", "u-1"));
        assert_eq!(
            run(port.get_technology_organization())
                .expect_err("foreign person company must fail"),
            mismatch
        );
        let (port, _) = org_port(org_body("co1", "co2", "u-1"));
        assert_eq!(
            run(port.get_technology_organization())
                .expect_err("foreign position company must fail"),
            mismatch
        );
        let (port, _) = org_port(org_body("co1", "co1", "u-2"));
        assert_eq!(
            run(port.get_technology_organization())
                .expect_err("stale actor must fail"),
            AdminError::Unavailable("technology organization actor mismatch".into())
        );
        let rec = OrgRec::new(&org_body("co1", "co1", "u-1"));
        let port = HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            OrgRec {
                calls: rec.calls.clone(),
                body: org_body("co1", "co1", "u-1"),
            },
        )
        .with_context_user("u-1");
        assert_eq!(
            run(port.get_technology_organization())
                .expect_err("missing company context must fail"),
            AdminError::Invalid(
                "Company context is required for technology organization.".into()
            )
        );
        assert!(rec.calls().is_empty());
        let rec = OrgRec::new(&org_body("co1", "co1", "u-1"));
        let port = HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            OrgRec {
                calls: rec.calls.clone(),
                body: org_body("co1", "co1", "u-1"),
            },
        )
        .with_context(record_ctx());
        assert_eq!(
            run(port.get_technology_organization())
                .expect_err("missing actor context must fail"),
            AdminError::Invalid(
                "Authenticated user context is required for technology organization.".into()
            )
        );
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn technology_organization_allows_multiple_engagements_per_person() {
        let second_person = |engagement_id: &str| {
            format!(
                "{{\"person_id\":\"person-1\",\"user_id\":\"u-1\",\"legal_name\":\"Ada Lovelace\",\"email\":null,\"engagement_id\":\"{engagement_id}\",\"engagement_version\":1,\"person_version\":2,\"company_id\":\"co1\",\"branch_id\":null,\"department_id\":null,\"position_id\":\"pos-1\",\"manager_person_id\":null,\"level_id\":\"lvl-6\",\"level_number\":6,\"level_name\":\"Staff\",\"status\":\"active\",\"person_status\":\"active\",\"start_date\":\"2026-01-05\",\"end_date\":null,\"job_title\":\"Clerk\",\"issues\":[]}}"
            )
        };
        let two_engagements = org_body("co1", "co1", "u-1").replacen(
            "],\"nodes\"",
            &format!(",{}],\"nodes\"", second_person("eng-2")),
            1,
        );
        let (port, _) = org_port(two_engagements);
        let got = run(port.get_technology_organization())
            .expect("one person with two engagements must be valid");
        assert_eq!(got.people.len(), 2);
        assert_eq!(got.people[0].person_id, "person-1");
        assert_eq!(got.people[1].person_id, "person-1");
        assert_eq!(got.people[0].engagement_id, "eng-1");
        assert_eq!(got.people[1].engagement_id, "eng-2");
        let duplicate_engagement = org_body("co1", "co1", "u-1").replacen(
            "],\"nodes\"",
            &format!(",{}],\"nodes\"", second_person("eng-1")),
            1,
        );
        let (port, _) = org_port(duplicate_engagement);
        assert_eq!(
            run(port.get_technology_organization())
                .expect_err("duplicate engagement must fail"),
            AdminError::Unavailable("malformed technology organization".into())
        );
    }

    #[test]
    fn technology_organization_person_read_matches_exact_person_id() {
        let (port, rec) = org_port(org_body("co1", "co1", "u-1"));
        let got = run(port.get_person("person-1")).expect("person record");
        let got = got.expect("person-1 must exist");
        assert_eq!(got.person_id, "person-1");
        assert_eq!(got.engagement_id, "eng-1");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.legal_name, "Ada Lovelace");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "http://127.0.0.1:4100/api/v1/holdings/acme/people/access"
        );
        let (port, _) = org_port(org_body("co1", "co1", "u-1"));
        assert_eq!(
            run(port.get_person("missing")).expect("missing person"),
            None
        );
        let (port, _) = org_port(org_body("co1", "co1", "u-1"));
        assert_eq!(
            run(port.get_person("person-1 ")).expect("inexact person id"),
            None
        );
        let (port, _) = org_port(org_body("co1", "co1", "u-1"));
        assert_eq!(
            run(port.get_record(RecordKind::Person, "person-1")).expect("person detail"),
            Some(RecordDetail::Person(TechnologyOrganizationPerson {
                person_id: "person-1".into(),
                user_id: Some("u-1".into()),
                legal_name: "Ada Lovelace".into(),
                email: None,
                engagement_id: "eng-1".into(),
                engagement_version: 1,
                person_version: 2,
                company_id: "co1".into(),
                branch_id: None,
                department_id: None,
                position_id: Some("pos-1".into()),
                manager_person_id: None,
                level_id: Some("lvl-6".into()),
                level_number: Some(6),
                level_name: Some("Staff".into()),
                status: "active".into(),
                person_status: "active".into(),
                start_date: "2026-01-05".into(),
                end_date: None,
                job_title: "Clerk".into(),
                issues: Vec::new(),
            }))
        );
    }

    #[test]
    fn technology_organization_person_read_rejects_multiple_engagements() {
        let second_person = "{\"person_id\":\"person-1\",\"user_id\":\"u-1\",\"legal_name\":\"Ada Lovelace\",\"email\":null,\"engagement_id\":\"eng-2\",\"engagement_version\":1,\"person_version\":2,\"company_id\":\"co1\",\"branch_id\":null,\"department_id\":null,\"position_id\":\"pos-1\",\"manager_person_id\":null,\"level_id\":\"lvl-6\",\"level_number\":6,\"level_name\":\"Staff\",\"status\":\"ended\",\"person_status\":\"active\",\"start_date\":\"2025-01-05\",\"end_date\":\"2025-12-31\",\"job_title\":\"Clerk\",\"issues\":[]}";
        let two_engagements = org_body("co1", "co1", "u-1").replacen(
            "],\"nodes\"",
            &format!(",{}],\"nodes\"", second_person),
            1,
        );
        let (port, _) = org_port(two_engagements);
        assert_eq!(
            run(port.get_person("person-1"))
                .expect_err("multiple engagements for person must fail"),
            AdminError::Unavailable("multiple engagements for person".into())
        );
        let (port, _) = org_port(org_body("co1", "co1", "u-1").replacen(
            "],\"nodes\"",
            &format!(",{}],\"nodes\"", second_person),
            1,
        ));
        assert_eq!(
            run(port.get_record(RecordKind::Person, "person-1"))
                .expect_err("multiple engagements for person must fail"),
            AdminError::Unavailable("multiple engagements for person".into())
        );
    }

    #[test]
    fn technology_organization_person_read_rejects_foreign_company() {
        let (port, _) = org_port(org_body("co2", "co1", "u-1"));
        assert_eq!(
            run(port.get_person("person-1"))
                .expect_err("foreign person company must fail"),
            AdminError::Unavailable("company mismatch in technology organization".into())
        );
    }

    struct WrongPerson;

    impl AdminPort for WrongPerson {
        fn get_record<'a>(
            &'a self,
            _kind: RecordKind,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordDetail>> {
            Box::pin(async move {
                Ok(Some(RecordDetail::Person(TechnologyOrganizationPerson {
                    person_id: "person-2".into(),
                    user_id: Some("u-1".into()),
                    legal_name: "Ada Lovelace".into(),
                    email: None,
                    engagement_id: "eng-1".into(),
                    engagement_version: 1,
                    person_version: 2,
                    company_id: "co1".into(),
                    branch_id: None,
                    department_id: None,
                    position_id: Some("pos-1".into()),
                    manager_person_id: None,
                    level_id: Some("lvl-6".into()),
                    level_number: Some(6),
                    level_name: Some("Staff".into()),
                    status: "active".into(),
                    person_status: "active".into(),
                    start_date: "2026-01-05".into(),
                    end_date: None,
                    job_title: "Clerk".into(),
                    issues: Vec::new(),
                })))
            })
        }
    }

    #[test]
    fn person_read_rejects_mismatched_id() {
        let port = WrongPerson;
        assert_eq!(
            run(port.get_person("person-1")).expect_err("mismatched person id must fail"),
            AdminError::Unavailable("person id mismatch".into())
        );
    }

    fn tech_body(company: &str, ended_at: &str, active: &str) -> String {
        format!(
            "{{\"data\":{{\"applications\":[{{\"id\":\"app-1\",\"company_id\":\"{company}\",\"person_id\":\"p-1\",\"engagement_id\":\"e-1\",\"position_id\":null,\"package_id\":\"pkg-1\",\"package_revision\":2,\"source_kind\":\"position\",\"valid_from\":1000,\"valid_until\":2000,\"ended_at\":{ended_at},\"created_at\":900,\"active\":{active}}}],\"operations\":[{{\"id\":\"op-1\",\"status\":\"completed\",\"version\":3,\"last_error\":null,\"steps\":[],\"created_at\":950,\"reviewsPending\":0}}]}},\"context\":{{}}}}"
        )
    }

    #[test]
    fn technology_workspace_requires_company_and_rejects_inconsistent_rows() {
        let rec = GetRec::new(200, &tech_body("co1", "null", "true"));
        let port = http_get(rec.clone()).with_context(usage_ctx());
        let got = run(port.get_technology_workspace()).expect("technology workspace");
        assert_eq!(got.applications.len(), 1);
        assert_eq!(got.applications[0].company_id, "co1");
        assert!(got.applications[0].active);
        assert_eq!(got.operations.len(), 1);
        assert_eq!(got.operations[0].id, "op-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/technology"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name.as_str() == "x-erpx-context-company" && value.as_str() == "co1"));
        let rec = GetRec::new(200, &tech_body("co1", "null", "true"));
        let bare = http_get(rec.clone());
        assert_eq!(
            run(bare.get_technology_workspace())
                .expect_err("missing company context must fail"),
            AdminError::Invalid(
                "Company context is required for technology workspace.".into()
            )
        );
        assert!(rec.calls().is_empty());
        let foreign = http_get(GetRec::new(200, &tech_body("co2", "null", "true")))
            .with_context(usage_ctx());
        assert_eq!(
            run(foreign.get_technology_workspace())
                .expect_err("foreign company must fail"),
            AdminError::Unavailable("company mismatch in technology workspace".into())
        );
        let ended_active =
            http_get(GetRec::new(200, &tech_body("co1", "1500", "true")))
                .with_context(usage_ctx());
        assert_eq!(
            run(ended_active.get_technology_workspace())
                .expect_err("ended active application must fail"),
            AdminError::Unavailable("malformed technology application row".into())
        );
        let extra_body = tech_body("co1", "null", "true")
            .replacen("\"operations\"", "\"extra\":true,\"operations\"", 1);
        let extra = http_get(GetRec::new(200, &extra_body)).with_context(usage_ctx());
        assert_eq!(
            run(extra.get_technology_workspace())
                .expect_err("extra top-level key must fail"),
            AdminError::Unavailable("malformed technology workspace".into())
        );
    }

    fn dir_work_body(status: &str, job_id: &str) -> String {
        format!(
            "{{\"data\":{{\"cases\":[],\"connections\":[{{\"id\":\"conn-1\"}}],\"jobs\":[{{\"id\":\"{job_id}\",\"connection_id\":\"conn-1\",\"status\":\"{status}\",\"version\":2,\"definition\":{{\"action\":{{\"kind\":\"account.create\"}},\"reason\":\"needs access\"}},\"last_error\":\"FRESH_MFA_REQUIRED\",\"result\":null,\"review_id\":null,\"created_at\":950,\"approval_mode\":\"direct\",\"steps\":[{{\"index\":0,\"status\":\"completed\"}}]}}],\"canApply\":true,\"canManage\":true,\"canReview\":false}},\"context\":{{}}}}"
        )
    }

    #[test]
    fn directory_work_read_validates_jobs_and_flags() {
        let rec = GetRec::new(200, &dir_work_body("blocked", "op-1"));
        let port = http_get(rec.clone()).with_context(usage_ctx());
        let got = run(port.get_directory_work()).expect("directory work");
        assert_eq!(got.jobs.len(), 1);
        assert_eq!(got.jobs[0].id, "op-1");
        assert_eq!(got.jobs[0].connection_id, "conn-1");
        assert_eq!(got.jobs[0].action_kind, "account.create");
        assert_eq!(got.jobs[0].reason, "needs access");
        assert_eq!(got.jobs[0].steps.len(), 1);
        assert_eq!(got.jobs[0].steps[0].index, 0);
        assert!(got.jobs[0].resumable(got.can_apply));
        assert!(got.jobs[0].cancellable(got.can_manage));
        assert!(got.can_apply && got.can_manage && !got.can_review);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/iam/directory-operations"
        );
        let bare = http_get(GetRec::new(200, &dir_work_body("blocked", "op-1")));
        assert_eq!(
            run(bare.get_directory_work())
                .expect_err("missing company context must fail"),
            AdminError::Invalid("Company context is required for directory work.".into())
        );
        let bad_status = http_get(GetRec::new(200, &dir_work_body("weird", "op-1")))
            .with_context(usage_ctx());
        assert_eq!(
            run(bad_status.get_directory_work())
                .expect_err("unknown job status must fail"),
            AdminError::Unavailable("malformed directory work job".into())
        );
        let dup_job = format!(
            "{{\"data\":{{\"cases\":[],\"connections\":[],\"jobs\":[{{\"id\":\"op-1\",\"connection_id\":\"conn-1\",\"status\":\"queued\",\"version\":1,\"definition\":{{\"action\":{{\"kind\":\"ou.create\"}},\"reason\":\"\"}},\"last_error\":null,\"result\":null,\"review_id\":null,\"created_at\":1,\"approval_mode\":\"direct\",\"steps\":[]}},{{\"id\":\"op-1\",\"connection_id\":\"conn-1\",\"status\":\"queued\",\"version\":1,\"definition\":{{\"action\":{{\"kind\":\"ou.create\"}},\"reason\":\"\"}},\"last_error\":null,\"result\":null,\"review_id\":null,\"created_at\":1,\"approval_mode\":\"direct\",\"steps\":[]}}],\"canApply\":false,\"canManage\":false,\"canReview\":false}},\"context\":{{}}}}"
        );
        let dup = http_get(GetRec::new(200, &dup_job)).with_context(usage_ctx());
        assert_eq!(
            run(dup.get_directory_work())
                .expect_err("duplicate job id must fail"),
            AdminError::Unavailable("malformed directory work".into())
        );
    }

    #[test]
    fn iam_assignment_record_reads_workspace_at_native_limit() {
        fn row(id: String) -> Value {
            serde_json::json!({
                "id": id,
                "user_id": "u1",
                "role": "employee",
                "company_id": "co1",
                "modules_json": "[]",
                "branch_id": null,
                "valid_from": 0,
                "valid_until": 1,
                "revoked_at": null,
                "version": 1,
                "scope_kind": "holding",
                "scope_node_id": null,
                "source": "manual",
                "active": true,
                "parent_id": null,
                "source_id": null,
                "identity_status": null,
                "login_policy": null,
                "person_id": null,
                "connection_id": null,
                "mapping_connection_id": null,
                "group_name": null,
                "identity_version": null,
                "observed_at": null,
                "directory_enabled": null
            })
        }
        let data = |rows: Vec<Value>| {
            serde_json::json!({
                "assignments": rows,
                "roles": [],
                "evaluatedAt": 0,
                "currentAssignmentId": "a0",
                "currentUserId": "u1",
                "scopeKind": "holding",
                "scopeNodeId": null
            })
        };
        let mut rows: Vec<Value> = (0..=IAM_LIMIT).map(|n| row(format!("a{n}"))).collect();
        assert_eq!(
            iam_workspace_of(&data(rows.clone()), Some("co1"), None, None)
                .map(|workspace| workspace.assignments.len()),
            Ok(IAM_LIMIT + 1)
        );
        rows.push(row("extra".to_owned()));
        assert!(iam_workspace_of(&data(rows), Some("co1"), None, None).is_err());
    }

    #[test]
    fn iam_record_binds_tenant_section_and_permission() {
        fn assignment(id: &str, user_id: &str, company_id: &str) -> IamAssignment {
            IamAssignment {
                id: id.into(),
                user_id: user_id.into(),
                role: "employee".into(),
                company_id: company_id.into(),
                branch_id: None,
                valid_from: 0,
                valid_until: 1,
                revoked_at: None,
                version: 1,
                scope_kind: "holding".into(),
                scope_node_id: None,
                source: "manual".into(),
                active: true,
            }
        }
        let workspace = IamWorkspace {
            assignments: vec![
                assignment("a1", "u1", "co1"),
                assignment("a2", "u2", "co1"),
            ],
            roles: vec![IamRole {
                id: "employee".into(),
                name: "Employee".into(),
                status: "active".into(),
                revision: 1,
            }],
            groups: vec![IamGroup {
                id: "conn-1:ext-9".into(),
                connection_id: "conn-1".into(),
                external_id: "ext-9".into(),
                name: "Ops".into(),
                company_id: "co1".into(),
            }],
            evaluated_at: 0,
            current_assignment_id: "a1".into(),
            current_user_id: "u1".into(),
            scope_kind: "holding".into(),
            scope_node_id: None,
        };
        let read = Access {
            iam_read: true,
            manage_erpx_access: true,
            ..Access::none()
        };
        let got = iam_record(&workspace, &read, None).expect("default section");
        assert_eq!(got.section, IamRoute::Overview);
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.assignment_ids, vec!["a1".to_owned(), "a2".to_owned()]);
        assert_eq!(got.group_ids, vec!["conn-1:ext-9".to_owned()]);
        assert_eq!(
            iam_record(&workspace, &Access::none(), Some("users")),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            iam_record(&workspace, &read, Some("my-access")),
            Err(AdminError::Forbidden)
        );
        let me = Access {
            iam_self: true,
            manage_erpx_access: true,
            ..Access::none()
        };
        let got = iam_record(&workspace, &me, Some("my-access")).expect("my access");
        assert_eq!(got.section, IamRoute::MyAccess);
        assert_eq!(got.assignment_ids, vec!["a1".to_owned()]);
        assert_eq!(
            iam_record(&workspace, &me, Some("matrix")),
            Err(AdminError::Forbidden)
        );
        for (section, route) in [
            ("roles", IamRoute::Roles),
            ("groups", IamRoute::Groups),
            ("connections", IamRoute::Connections),
        ] {
            let got = iam_record(&workspace, &read, Some(section)).expect("iam section");
            assert_eq!(got.section, route);
            assert_eq!(got.company_id, "co1");
            assert_eq!(route.as_str(), section);
            assert_eq!(
                iam_record(&workspace, &me, Some(section)),
                Err(AdminError::Forbidden)
            );
            assert_eq!(
                iam_record(
                    &workspace,
                    &Access {
                        iam_read: true,
                        ..Access::none()
                    },
                    Some(section),
                ),
                Err(AdminError::Forbidden)
            );
        }
        assert_eq!(
            iam_record(&workspace, &read, Some("unknown")),
            Err(AdminError::NotFound)
        );
        let mut mixed = workspace.clone();
        mixed.assignments.push(assignment("a3", "u3", "co2"));
        assert_eq!(
            iam_record(&mixed, &read, Some("overview")),
            Err(AdminError::Unavailable(
                "company mismatch in iam assignment workspace".into()
            ))
        );
        let mut empty = workspace.clone();
        empty.assignments.clear();
        assert_eq!(
            iam_record(&empty, &read, Some("overview")),
            Err(AdminError::Unavailable(
                "company mismatch in iam assignment workspace".into()
            ))
        );
        let mut blank = workspace.clone();
        blank.assignments = vec![assignment("a9", "u9", "")];
        assert_eq!(
            iam_record(&blank, &read, Some("roles")),
            Err(AdminError::Unavailable(
                "company mismatch in iam assignment workspace".into()
            ))
        );
        let mut group_mixed = workspace.clone();
        group_mixed.groups[0].company_id = "co2".into();
        assert_eq!(
            iam_record(&group_mixed, &read, Some("overview")),
            Err(AdminError::Unavailable(
                "company mismatch in iam group workspace".into()
            ))
        );
        let mut group_blank = workspace.clone();
        group_blank.groups[0].id.clear();
        assert_eq!(
            iam_record(&group_blank, &read, Some("overview")),
            Err(AdminError::Unavailable(
                "malformed iam group workspace".into()
            ))
        );
        let mut group_dup = workspace.clone();
        group_dup.groups.push(group_dup.groups[0].clone());
        assert_eq!(
            iam_record(&group_dup, &read, Some("overview")),
            Err(AdminError::Unavailable(
                "malformed iam group workspace".into()
            ))
        );
    }

    #[test]
    fn billing_record_binds_tenant_and_permission() {
        let workspace = BillingWorkspace {
            now: 0,
            account: Some(BillingAccount {
                holding_id: "h1".into(),
                version: 3,
                customer_id: None,
                payment_mode: "card".into(),
                consent_at: None,
                setup_state: None,
                card_present: false,
            }),
            enrollment: None,
            plans: vec![BillingPlan {
                id: "standard".into(),
                revision: 1,
                name: "Standard".into(),
                support_satang: 0,
                effective_month: "2026-06".into(),
            }],
            periods: vec![BillingPeriod {
                id: "p1".into(),
                month: "2026-06".into(),
                start_at: 0,
                end_at: 1,
                plan_id: "standard".into(),
                plan_revision: 1,
                support_satang: 0,
                costs_complete: false,
                closed_at: None,
            }],
            costs: vec![BillingCost {
                id: "c1".into(),
                period_id: "p1".into(),
                category: "hosting".into(),
                amount_satang: 100,
                service_start: 0,
                service_end: 1,
                note: "".into(),
                simulated: false,
                evidence_id: None,
                invoice_id: None,
                original_invoice_id: None,
            }],
            invoices: vec![BillingInvoice {
                id: "i1".into(),
                period_id: "p1".into(),
                kind: "invoice".into(),
                status: "open".into(),
                total_satang: 100,
                line_count: 1,
                stripe_id: None,
                has_hosted_url: false,
                has_pdf_url: false,
                due_at: None,
                payment_state: None,
                created_at: 0,
                original_invoice_id: None,
            }],
            audit: Vec::new(),
            jobs: Vec::new(),
            legacy: None,
            can_manage: false,
        };
        let auditor = Access {
            manage_erpx_access: true,
            role: Some("platform_auditor".into()),
            ..Access::none()
        };
        let got = billing_record(&workspace, &auditor, "h1").expect("billing record");
        assert_eq!(got.holding_id, "h1");
        assert!(!got.can_manage);
        assert_eq!(got.account_version, Some(3));
        assert_eq!(got.plan_ids, vec!["standard".to_owned()]);
        assert_eq!(got.period_ids, vec!["p1".to_owned()]);
        assert_eq!(got.cost_ids, vec!["c1".to_owned()]);
        assert_eq!(got.invoice_ids, vec!["i1".to_owned()]);
        assert_eq!(
            billing_record(&workspace, &Access::none(), "h1"),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            billing_record(
                &workspace,
                &Access {
                    manage_erpx_access: true,
                    ..Access::none()
                },
                "h1",
            ),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            billing_record(
                &workspace,
                &Access {
                    role: Some("platform_admin".into()),
                    ..Access::none()
                },
                "h1",
            ),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            billing_record(&workspace, &auditor, ""),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            billing_record(&workspace, &auditor, "h2"),
            Err(AdminError::Unavailable(
                "billing workspace holding mismatch".into()
            ))
        );
    }

    #[test]
    fn billing_line_record_binds_tenant_and_permission() {
        let workspace = BillingWorkspace {
            now: 0,
            account: Some(BillingAccount {
                holding_id: "h1".into(),
                version: 3,
                customer_id: None,
                payment_mode: "card".into(),
                consent_at: None,
                setup_state: None,
                card_present: false,
            }),
            enrollment: None,
            plans: Vec::new(),
            periods: Vec::new(),
            costs: Vec::new(),
            invoices: vec![BillingInvoice {
                id: "i1".into(),
                period_id: "p1".into(),
                kind: "invoice".into(),
                status: "open".into(),
                total_satang: 100,
                line_count: 1,
                stripe_id: None,
                has_hosted_url: false,
                has_pdf_url: false,
                due_at: None,
                payment_state: None,
                created_at: 0,
                original_invoice_id: None,
            }],
            audit: Vec::new(),
            jobs: Vec::new(),
            legacy: None,
            can_manage: false,
        };
        let line = BillingLine {
            id: "i1:0".into(),
            invoice_id: "i1".into(),
            description: "November hosting".into(),
            amount_satang: 100,
            service_start: 0,
            service_end: 1,
            cost_id: None,
            simulated: false,
        };
        let auditor = Access {
            manage_erpx_access: true,
            role: Some("platform_auditor".into()),
            ..Access::none()
        };
        let got = billing_line_record(&workspace, &auditor, "h1", &line, "overview")
            .expect("billing line record");
        assert_eq!(got.line, line);
        assert_eq!(got.holding_id, "h1");
        assert!(!got.can_manage);
        assert_eq!(
            billing_line_record(&workspace, &auditor, "h1", &line, "detail"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            billing_line_record(&workspace, &Access::none(), "h1", &line, "overview"),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            billing_line_record(&workspace, &auditor, "h2", &line, "overview"),
            Err(AdminError::Unavailable(
                "billing workspace holding mismatch".into()
            ))
        );
        let foreign = BillingLine {
            id: "i9:0".into(),
            invoice_id: "i9".into(),
            ..line.clone()
        };
        assert_eq!(
            billing_line_record(&workspace, &auditor, "h1", &foreign, "overview"),
            Err(AdminError::NotFound)
        );
        let malformed = BillingLine {
            id: "other:0".into(),
            ..line.clone()
        };
        assert_eq!(
            billing_line_record(&workspace, &auditor, "h1", &malformed, "overview"),
            Err(AdminError::Unavailable(
                "malformed billing line row".into()
            ))
        );
    }

    #[test]
    fn usage_record_binds_month_and_permission() {
        fn item(id: &str, holding_id: &str, period: &str) -> UsageItem {
            UsageItem {
                id: id.into(),
                holding_id: holding_id.into(),
                company_id: "co1".into(),
                company_name: "Company".into(),
                branch_id: None,
                branch_name: None,
                kind: "ai".into(),
                quantity: 1,
                unit: "unit".into(),
                period: period.into(),
                source: "metered".into(),
                pricing_status: "priced".into(),
                funding_source: "platform".into(),
                input_tokens: 0,
                output_tokens: 0,
                average_daily_bytes: 0,
                request_status: None,
                gateway_status: None,
                provider: None,
                cost_status: "pending".into(),
                verified_cost_satang: None,
                cost_evidence_key: None,
                cost_reconciled_at: None,
            }
        }
        fn group(id: &str, holding_id: &str, period: &str) -> UsageGroup {
            UsageGroup {
                id: id.into(),
                name: id.into(),
                period: period.into(),
                holding_id: holding_id.into(),
                company_id: None,
                branch_id: None,
                unassigned: false,
            }
        }
        let report = UsageReport {
            items: vec![
                item("i1", "h1", "2026-06"),
                item("i2", "h2", "2026-06"),
            ],
            groups: vec![group("h1", "h1", "2026-06"), group("h2", "h2", "2026-06")],
        };
        let auditor = Access {
            manage_erpx_access: true,
            role: Some("platform_auditor".into()),
            ..Access::none()
        };
        let got = usage_record(&report, &auditor, "2026-06", None).expect("usage record");
        assert_eq!(got.month, "2026-06");
        assert_eq!(got.holding_id, None);
        assert_eq!(got.item_ids, vec!["i1".to_owned(), "i2".to_owned()]);
        assert_eq!(got.group_ids, vec!["h1".to_owned(), "h2".to_owned()]);
        let got = usage_record(&report, &auditor, "2026-06", Some("h1")).expect("holding filter");
        assert_eq!(got.holding_id, Some("h1".to_owned()));
        assert_eq!(got.item_ids, vec!["i1".to_owned()]);
        assert_eq!(got.group_ids, vec!["h1".to_owned()]);
        assert_eq!(
            usage_record(&report, &Access::none(), "2026-06", None),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            usage_record(
                &report,
                &Access {
                    manage_erpx_access: true,
                    ..Access::none()
                },
                "2026-06",
                None,
            ),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            usage_record(
                &report,
                &Access {
                    role: Some("platform_admin".into()),
                    ..Access::none()
                },
                "2026-06",
                None,
            ),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            usage_record(&report, &auditor, "2026-13", None),
            Err(AdminError::Invalid(
                "Use a UTC month as YYYY-MM.".into()
            ))
        );
        let mut mixed = UsageReport {
            items: vec![item("i1", "h1", "2026-05")],
            groups: Vec::new(),
        };
        assert_eq!(
            usage_record(&mixed, &auditor, "2026-06", None),
            Err(AdminError::Unavailable(
                "usage report month mismatch".into()
            ))
        );
        mixed.items.clear();
        mixed.groups = vec![group("h1", "h1", "2026-05")];
        assert_eq!(
            usage_record(&mixed, &auditor, "2026-06", None),
            Err(AdminError::Unavailable(
                "usage report month mismatch".into()
            ))
        );
    }

    #[test]
    fn iam_assignment_record_binds_tenant_section_and_permission() {
        fn assignment(id: &str, company_id: &str) -> IamAssignment {
            IamAssignment {
                id: id.into(),
                user_id: "u1".into(),
                role: "employee".into(),
                company_id: company_id.into(),
                branch_id: None,
                valid_from: 0,
                valid_until: 1,
                revoked_at: None,
                version: 1,
                scope_kind: "holding".into(),
                scope_node_id: None,
                source: "manual".into(),
                active: true,
            }
        }
        let workspace = IamWorkspace {
            assignments: vec![assignment("a1", "co1"), assignment("a2", "co1")],
            roles: Vec::new(),
            groups: Vec::new(),
            evaluated_at: 0,
            current_assignment_id: "a1".into(),
            current_user_id: "u1".into(),
            scope_kind: "holding".into(),
            scope_node_id: None,
        };
        let read = Access {
            iam_read: true,
            ..Access::none()
        };
        let got = iam_assignment_record(&workspace, &read, "a1", "overview")
            .expect("permitted overview record");
        assert_eq!(got.assignment.id, "a1");
        assert_eq!(got.company_id, "co1");
        assert_eq!(
            iam_assignment_record(&workspace, &Access::none(), "a1", "overview"),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            iam_assignment_record(
                &workspace,
                &Access {
                    manage_erpx_access: true,
                    ..Access::none()
                },
                "a1",
                "overview",
            ),
            Err(AdminError::Forbidden)
        );
        for section in ["history", "", "Overview"] {
            assert_eq!(
                iam_assignment_record(&workspace, &read, "a1", section),
                Err(AdminError::NotFound)
            );
        }
        assert_eq!(
            iam_assignment_record(&workspace, &read, "gone", "overview"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            iam_assignment_record(&workspace, &read, "", "overview"),
            Err(AdminError::NotFound)
        );
        let mut mixed = workspace.clone();
        mixed.assignments.push(assignment("a3", "co2"));
        assert_eq!(
            iam_assignment_record(&mixed, &read, "a1", "overview"),
            Err(AdminError::Unavailable(
                "company mismatch in iam assignment workspace".into()
            ))
        );
        let mut blank = workspace.clone();
        blank.assignments = vec![assignment("a9", "")];
        assert_eq!(
            iam_assignment_record(&blank, &read, "a9", "overview"),
            Err(AdminError::Unavailable(
                "company mismatch in iam assignment workspace".into()
            ))
        );
        assert_eq!(
            run(FixedIamAssignment.get_iam_assignment("")),
            Err(AdminError::Invalid("record id is required".into()))
        );
    }

    #[test]
    fn iam_group_record_binds_tenant_section_and_permission() {
        fn group(id: &str, company_id: &str) -> IamGroup {
            let (connection_id, external_id) = id.split_once(':').unwrap();
            IamGroup {
                id: id.into(),
                connection_id: connection_id.into(),
                external_id: external_id.into(),
                name: "Ops".into(),
                company_id: company_id.into(),
            }
        }
        let groups = vec![group("conn-1:ext-9", "co1"), group("conn-1:ext-2", "co1")];
        let manage = Access {
            iam_manage: true,
            ..Access::none()
        };
        let got = iam_group_record(&groups, &manage, "holding", None, "conn-1:ext-9", "overview")
            .expect("permitted overview record");
        assert_eq!(got.group.id, "conn-1:ext-9");
        assert_eq!(got.company_id, "co1");
        assert_eq!(
            iam_group_record(&groups, &Access::none(), "holding", None, "conn-1:ext-9", "overview"),
            Err(AdminError::Forbidden)
        );
        let directory = Access {
            directory_manage: true,
            ..Access::none()
        };
        assert!(
            iam_group_record(&groups, &directory, "holding", None, "conn-1:ext-9", "overview")
                .is_ok()
        );
        assert_eq!(
            iam_group_record(&groups, &directory, "branch", None, "conn-1:ext-9", "overview"),
            Err(AdminError::Forbidden)
        );
        for section in ["history", "", "Overview"] {
            assert_eq!(
                iam_group_record(&groups, &manage, "holding", None, "conn-1:ext-9", section),
                Err(AdminError::NotFound)
            );
        }
        assert_eq!(
            iam_group_record(&groups, &manage, "holding", None, "gone", "overview"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            iam_group_record(&groups, &manage, "holding", None, "", "overview"),
            Err(AdminError::NotFound)
        );
        let mut mixed = groups.clone();
        mixed.push(group("conn-2:ext-1", "co2"));
        assert_eq!(
            iam_group_record(&mixed, &manage, "holding", None, "conn-1:ext-9", "overview"),
            Err(AdminError::Unavailable(
                "company mismatch in iam group workspace".into()
            ))
        );
        let blank = vec![group("conn-1:ext-9", "")];
        assert_eq!(
            iam_group_record(&blank, &manage, "holding", None, "conn-1:ext-9", "overview"),
            Err(AdminError::Unavailable(
                "company mismatch in iam group workspace".into()
            ))
        );
    }

    #[test]
    fn iam_group_read_binds_tenant_and_rejects_mismatch() {
        const BODY: &str = r#"{"data":{"companyId":"co1","groups":[{"connection_id":"conn-1","external_id":"ext-9","name":"Ops"}]},"context":{}}"#;
        let port = http_get(GetRec::new(200, BODY)).with_context(usage_ctx());
        let got = run(port.get_iam_group("conn-1:ext-9")).expect("permitted group read");
        assert_eq!(got.map(|row| (row.id, row.company_id)), Some(("conn-1:ext-9".to_owned(), "co1".to_owned())));
        assert_eq!(run(port.get_iam_group("conn-1:gone")), Ok(None));
        assert_eq!(
            run(port.get_iam_group("")),
            Err(AdminError::Invalid("record id is required".into()))
        );
        let foreign = BODY.replace("\"companyId\":\"co1\"", "\"companyId\":\"co2\"");
        assert_ne!(foreign, BODY);
        let port = http_get(GetRec::new(200, &foreign)).with_context(usage_ctx());
        assert_eq!(
            run(port.get_iam_group("conn-1:ext-9")),
            Err(AdminError::Unavailable(
                "company mismatch in iam group workspace".into()
            ))
        );
    }

    #[test]
    fn iam_group_read_tolerates_blank_names_and_large_workspace() {
        const BODY: &str = r#"{"data":{"companyId":"co1","groups":[{"connection_id":"conn-1","external_id":"bad","name":""},{"connection_id":"conn-1","external_id":"null-name","name":null},{"name":"NoId"},{"connection_id":"conn-1","external_id":"ext-9","name":null}]},"context":{}}"#;
        let port = http_get(GetRec::new(200, BODY)).with_context(usage_ctx());
        let got = run(port.get_iam_group("conn-1:ext-9"))
            .expect("unrelated blank names must not fail detail read");
        assert_eq!(
            got.map(|row| (row.id, row.name, row.company_id)),
            Some((
                "conn-1:ext-9".to_owned(),
                String::new(),
                "co1".to_owned()
            ))
        );
        const BLANK: &str = r#"{"data":{"companyId":"co1","groups":[{"connection_id":"conn-1","external_id":"ext-9","name":""}]},"context":{}}"#;
        let port = http_get(GetRec::new(200, BLANK)).with_context(usage_ctx());
        let got = run(port.get_iam_group("conn-1:ext-9")).expect("blank target name read");
        assert_eq!(got.map(|row| row.name), Some(String::new()));
        let mut rows = vec![r#"{"connection_id":"conn-1","external_id":"bad","name":""}"#.to_owned()];
        rows.extend((0..IAM_LIMIT).map(|n| {
            format!(r#"{{"connection_id":"conn-1","external_id":"ext-{n}","name":"Ops"}}"#)
        }));
        rows.push(r#"{"connection_id":"conn-1","external_id":"ext-target","name":"Ops"}"#.to_owned());
        let body = format!(
            r#"{{"data":{{"companyId":"co1","groups":[{}]}},"context":{{}}}}"#,
            rows.join(",")
        );
        let port = http_get(GetRec::new(200, &body)).with_context(usage_ctx());
        let got = run(port.get_iam_group("conn-1:ext-target"))
            .expect("group beyond the former list cap must read");
        assert_eq!(
            got.map(|row| row.id),
            Some("conn-1:ext-target".to_owned())
        );
        const DUPE: &str = r#"{"data":{"companyId":"co1","groups":[{"connection_id":"conn-1","external_id":"ext-9","name":"Ops"},{"connection_id":"conn-1","external_id":"ext-9","name":"Ops"}]},"context":{}}"#;
        let port = http_get(GetRec::new(200, DUPE)).with_context(usage_ctx());
        assert_eq!(
            run(port.get_iam_group("conn-1:ext-9")),
            Err(AdminError::Unavailable(
                "malformed iam group workspace".into()
            ))
        );
        let rows: Vec<String> = (0..=IAM_GROUP_LIMIT)
            .map(|n| {
                format!(r#"{{"connection_id":"conn-1","external_id":"ext-{n}","name":"Ops"}}"#)
            })
            .collect();
        let body = format!(
            r#"{{"data":{{"companyId":"co1","groups":[{}]}},"context":{{}}}}"#,
            rows.join(",")
        );
        let port = http_get(GetRec::new(200, &body)).with_context(usage_ctx());
        assert_eq!(
            run(port.get_iam_group("conn-1:gone")),
            Err(AdminError::Unavailable(
                "malformed iam group workspace".into()
            ))
        );
    }

    #[test]
    fn iam_workspace_accepts_shared_builtin_roles() {
        fn role(id: &str, company_id: &str) -> Value {
            serde_json::json!({
                "id": id,
                "name": id,
                "companyId": company_id,
                "revision": 1,
                "builtIn": company_id == "*",
                "permissions": ["iam.read"],
                "grantablePermissions": [],
                "scopes": ["holding"],
                "status": "active"
            })
        }
        let assignment = serde_json::json!({
            "id": "a1",
            "user_id": "u1",
            "role": "employee",
            "company_id": "co1",
            "modules_json": "[]",
            "branch_id": null,
            "valid_from": 0,
            "valid_until": 1,
            "revoked_at": null,
            "version": 1,
            "scope_kind": "holding",
            "scope_node_id": null,
            "source": "manual",
            "active": true,
            "parent_id": null,
            "source_id": null,
            "identity_status": null,
            "login_policy": null,
            "person_id": null,
            "connection_id": null,
            "mapping_connection_id": null,
            "group_name": null,
            "identity_version": null,
            "observed_at": null,
            "directory_enabled": null
        });
        let data = |roles: Vec<Value>| {
            serde_json::json!({
                "assignments": [assignment.clone()],
                "roles": roles,
                "evaluatedAt": 0,
                "currentAssignmentId": "a1",
                "currentUserId": "u1",
                "scopeKind": "holding",
                "scopeNodeId": null
            })
        };
        let shared = vec![role("employee", "*"), role("custom_clerk", "co1")];
        assert_eq!(
            iam_workspace_of(&data(shared.clone()), Some("co1"), None, None).map(|workspace| workspace
                .roles
                .iter()
                .map(|role| role.id.clone())
                .collect::<Vec<_>>()),
            Ok(vec!["employee".to_owned(), "custom_clerk".to_owned()])
        );
        assert!(iam_workspace_of(&data(shared), None, None, None).is_ok());
        assert!(iam_workspace_of(
            &data(vec![role("employee", "*"), role("custom_clerk", "co2")]),
            Some("co1"), None, None
        )
        .is_err());
        assert!(iam_workspace_of(&data(vec![role("employee", "co2")]), Some("co1"), None, None).is_err());
        assert!(iam_workspace_of(&data(vec![role("employee", "*")]), Some("co2"), None, None).is_err());
    }

    #[test]
    fn iam_workspace_integrates_authorized_groups_list() {
        let assignment = serde_json::json!({
            "id": "a1",
            "user_id": "u1",
            "role": "employee",
            "company_id": "co1",
            "modules_json": "[]",
            "branch_id": null,
            "valid_from": 0,
            "valid_until": 1,
            "revoked_at": null,
            "version": 1,
            "scope_kind": "holding",
            "scope_node_id": null,
            "source": "manual",
            "active": true,
            "parent_id": null,
            "source_id": null,
            "identity_status": null,
            "login_policy": null,
            "person_id": null,
            "connection_id": null,
            "mapping_connection_id": null,
            "group_name": null,
            "identity_version": null,
            "observed_at": null,
            "directory_enabled": null
        });
        let data = |company_id: Option<&str>, groups: Option<Value>| {
            let mut value = serde_json::json!({
                "assignments": [assignment.clone()],
                "roles": [],
                "evaluatedAt": 0,
                "currentAssignmentId": "a1",
                "currentUserId": "u1",
                "scopeKind": "holding",
                "scopeNodeId": null
            });
            if let Some(company_id) = company_id {
                value["companyId"] = serde_json::json!(company_id);
            }
            if let Some(groups) = groups {
                value["groups"] = groups;
            }
            value
        };
        let group = |external_id: &str, name: Value| {
            serde_json::json!({
                "connection_id": "conn-1",
                "external_id": external_id,
                "name": name
            })
        };
        let listed = data(
            Some("co1"),
            Some(serde_json::json!([
                group("ext-9", serde_json::json!("Ops")),
                serde_json::json!({"name": "NoId"}),
                group("ext-2", Value::Null)
            ])),
        );
        assert_eq!(
            iam_workspace_of(&listed, Some("co1"), None, None).map(|workspace| workspace
                .groups
                .iter()
                .map(|row| (row.id.clone(), row.company_id.clone(), row.name.clone()))
                .collect::<Vec<_>>()),
            Ok(vec![
                ("conn-1:ext-9".to_owned(), "co1".to_owned(), "Ops".to_owned()),
                ("conn-1:ext-2".to_owned(), "co1".to_owned(), "".to_owned())
            ])
        );
        assert_eq!(
            iam_workspace_of(&data(None, None), Some("co1"), None, None)
                .map(|workspace| workspace.groups.len()),
            Ok(0)
        );
        assert_eq!(
            iam_workspace_of(
                &data(Some("co2"), Some(serde_json::json!([group("ext-9", serde_json::json!("Ops"))]))),
                Some("co1"),
                None,
                None
            ),
            Err(AdminError::Unavailable(
                "company mismatch in iam group workspace".into()
            ))
        );
        assert!(iam_workspace_of(
            &data(
                Some("co1"),
                Some(serde_json::json!([
                    group("ext-9", serde_json::json!("Ops")),
                    group("ext-9", serde_json::json!("Ops"))
                ]))
            ),
            Some("co1"),
            None,
            None
        )
        .is_err());
        assert!(iam_workspace_of(
            &data(Some("co1"), Some(serde_json::json!({"connection_id": "conn-1"}))),
            Some("co1"),
            None,
            None
        )
        .is_err());
        assert!(iam_workspace_of(
            &data(
                Some("co1"),
                Some(Value::Array(
                    vec![serde_json::json!({}); IAM_GROUP_LIMIT + 1]
                ))
            ),
            Some("co1"),
            None,
            None
        )
        .is_err());
        let unbound = serde_json::json!({
            "assignments": [],
            "roles": [],
            "groups": [group("ext-9", serde_json::json!("Ops"))],
            "evaluatedAt": 0,
            "currentAssignmentId": "a1",
            "currentUserId": "u1",
            "scopeKind": "holding",
            "scopeNodeId": null
        });
        assert!(iam_workspace_of(&unbound, None, None, None).is_err());
    }

    fn billing_line_data(lines_json: &str) -> Value {
        serde_json::json!({
            "invoices": [{
                "id": "inv-1",
                "lines_json": lines_json
            }]
        })
    }

    #[test]
    fn billing_line_lookup_reads_invoice_lines_and_rejects_mismatched_ids() {
        let data = billing_line_data(
            r#"[{"description":"November hosting","amount":12500,"start":1730000000000,"end":1731000000000,"costId":"bc-1"},{"description":"Support","amount":9900,"start":1730000000000,"end":1733000000000,"simulated":true}]"#,
        );
        assert_eq!(
            billing_line_in(&data, "inv-1:0").expect("first billing line"),
            Some(BillingLine {
                id: "inv-1:0".into(),
                invoice_id: "inv-1".into(),
                description: "November hosting".into(),
                amount_satang: 12500,
                service_start: 1730000000000,
                service_end: 1731000000000,
                cost_id: Some("bc-1".into()),
                simulated: false,
            })
        );
        assert_eq!(
            billing_line_in(&data, "inv-1:1")
                .expect("second billing line")
                .map(|row| (row.description, row.simulated, row.cost_id)),
            Some(("Support".into(), true, None))
        );
        for id in ["inv-1", "inv-1:2", "inv-1:0:extra", "inv-2:0", "gone"] {
            assert_eq!(
                billing_line_in(&data, id).expect("mismatched billing line id"),
                None,
                "{id}"
            );
        }
    }

    #[test]
    fn billing_line_lookup_rejects_malformed_line_row() {
        let data = billing_line_data(r#"[{"description":"November hosting"}]"#);
        assert_eq!(
            billing_line_in(&data, "inv-1:0").expect_err("malformed billing line must fail"),
            AdminError::Unavailable("malformed billing line row".into())
        );
    }

    #[test]
    fn billing_line_lookup_accepts_owner_multiline_description() {
        let simulated = format!("[Simulated] provider_ai: {}", "x".repeat(2000));
        assert_eq!(simulated.chars().count(), 2025);
        let lines_json = serde_json::to_string(&serde_json::json!([
            {"description": "November\nhosting\r\n\tUSD", "amount": 1, "start": 0, "end": 1},
            {"description": simulated, "amount": 2, "start": 0, "end": 1},
        ]))
        .expect("lines json");
        let data = billing_line_data(&lines_json);
        assert_eq!(
            billing_line_in(&data, "inv-1:0")
                .expect("multiline billing line")
                .map(|row| row.description),
            Some("November\nhosting\r\n\tUSD".into())
        );
        assert_eq!(
            billing_line_in(&data, "inv-1:1")
                .expect("2025 char billing line")
                .map(|row| row.description.chars().count()),
            Some(2025)
        );
        for description in ["x".repeat(2049), "bad\u{0001}line".into(), String::new()] {
            let row = serde_json::json!({
                "description": description, "amount": 1, "start": 0, "end": 1
            });
            assert_eq!(billing_line_of(&row, "inv-1", 0), None, "{description:?}");
        }
        let cost = serde_json::json!({
            "id": "bc-1", "period_id": "bp-1", "category": "hosting",
            "amount_satang": 1, "service_start": 0, "service_end": 1,
            "note": "first\nsecond", "simulated": true,
            "evidence_id": null, "invoice_id": null, "original_invoice_id": null
        });
        assert_eq!(
            billing_cost_of(&cost).map(|row| row.note),
            Some("first\nsecond".into())
        );
        let audit = serde_json::json!({
            "id": "ba-1", "actor": "u1", "action": "record-cost",
            "reason": "first\nsecond", "created_at": 1
        });
        assert_eq!(
            billing_audit_of(&audit).map(|row| row.reason),
            Some("first\nsecond".into())
        );
    }

    fn billing_source_data() -> Value {
        serde_json::json!({
            "holdingId": "h001",
            "measuredEvidence": {"ai": {"sources": [{
                "sourceKey": "ai-1",
                "companyId": "co1",
                "branchId": null,
                "provider": "provider-x",
                "fundingSource": "erpx",
                "requestStatus": "succeeded",
                "gatewayStatus": "ok",
                "providerUnits": null,
                "costStatus": "verified",
                "verifiedProviderCostSatang": 4200,
                "costEvidenceKey": null,
                "billableStatus": "billable"
            }]}},
            "sources": [{
                "kind": "seat",
                "description": "Seat source\npro-rated",
                "amountSatang": 9900,
                "sourceKey": "seat-1",
                "measuredQuantity": "31",
                "verifiedProviderCostSatang": null,
                "evidenceId": "ev-1",
                "statementId": null,
                "reconciliationStatus": "not_required",
                "provider": null,
                "fundingSource": null,
                "requestStatus": null,
                "providerUnits": null
            }, {
                "kind": "extra",
                "description": "Approved adjustment: Manual charge",
                "amountSatang": 5555,
                "sourceKey": "extra-1",
                "measuredQuantity": null,
                "verifiedProviderCostSatang": null,
                "evidenceId": "ev-extra-1",
                "statementId": null,
                "reconciliationStatus": "not_required",
                "provider": null,
                "fundingSource": null,
                "requestStatus": null,
                "providerUnits": null
            }]
        })
    }

    #[test]
    fn billing_source_lookup_reads_ai_and_rated_sources() {
        let data = billing_source_data();
        assert_eq!(
            billing_source_in(&data, "ai-1", "h001").expect("ai billing source"),
            Some(BillingSource {
                id: "ai-1".into(),
                kind: None,
                description: None,
                provider: Some("provider-x".into()),
                funding_source: Some("erpx".into()),
                request_status: Some("succeeded".into()),
                gateway_status: Some("ok".into()),
                measured_quantity: None,
                amount_satang: None,
                verified_provider_cost_satang: Some(4200),
                reconciliation_status: None,
                statement_id: None,
                evidence_id: None,
            })
        );
        assert_eq!(
            billing_source_in(&data, "seat-1", "h001").expect("rated billing source"),
            Some(BillingSource {
                id: "seat-1".into(),
                kind: Some("seat".into()),
                description: Some("Seat source\npro-rated".into()),
                provider: None,
                funding_source: None,
                request_status: None,
                gateway_status: None,
                measured_quantity: Some("31".into()),
                amount_satang: Some(9900),
                verified_provider_cost_satang: None,
                reconciliation_status: Some("not_required".into()),
                statement_id: None,
                evidence_id: Some("ev-1".into()),
            })
        );
        assert_eq!(
            billing_source_in(&data, "extra-1", "h001").expect("extra billing source"),
            Some(BillingSource {
                id: "extra-1".into(),
                kind: Some("extra".into()),
                description: Some("Approved adjustment: Manual charge".into()),
                provider: None,
                funding_source: None,
                request_status: None,
                gateway_status: None,
                measured_quantity: None,
                amount_satang: Some(5555),
                verified_provider_cost_satang: None,
                reconciliation_status: Some("not_required".into()),
                statement_id: None,
                evidence_id: Some("ev-extra-1".into()),
            })
        );
        for id in ["ai-2", "seat-2", "extra-2", "gone"] {
            assert_eq!(
                billing_source_in(&data, id, "h001").expect("mismatched billing source id"),
                None,
                "{id}"
            );
        }
    }

    #[test]
    fn billing_source_lookup_rejects_mismatched_holding_and_malformed_rows() {
        let data = billing_source_data();
        assert_eq!(
            billing_source_in(&data, "ai-1", "h002").expect_err("foreign holding must fail"),
            AdminError::Unavailable("billing source holding mismatch".into())
        );
        let mut no_holding = billing_source_data();
        no_holding.as_object_mut().expect("object").remove("holdingId");
        assert_eq!(
            billing_source_in(&no_holding, "ai-1", "h001")
                .expect_err("missing holding context must fail"),
            AdminError::Unavailable("malformed billing source row".into())
        );
        let mut bad_ai = billing_source_data();
        bad_ai["measuredEvidence"]["ai"]["sources"][0]
            .as_object_mut()
            .expect("object")
            .remove("sourceKey");
        assert_eq!(
            billing_source_in(&bad_ai, "ai-1", "h001").expect_err("malformed ai source must fail"),
            AdminError::Unavailable("malformed billing source row".into())
        );
        let mut bad_amount = billing_source_data();
        bad_amount["sources"][0]["amountSatang"] = serde_json::json!(100_000_001);
        assert_eq!(
            billing_source_in(&bad_amount, "seat-1", "h001")
                .expect_err("out-of-range amount must fail"),
            AdminError::Unavailable("malformed billing source row".into())
        );
    }

    struct WrongBillingSource;

    impl AdminPort for WrongBillingSource {
        fn get_record<'a>(
            &'a self,
            _kind: RecordKind,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordDetail>> {
            Box::pin(async move {
                Ok(Some(RecordDetail::BillingSource(BillingSource {
                    id: "ai-2".into(),
                    kind: None,
                    description: None,
                    provider: None,
                    funding_source: Some("erpx".into()),
                    request_status: None,
                    gateway_status: None,
                    measured_quantity: None,
                    amount_satang: None,
                    verified_provider_cost_satang: None,
                    reconciliation_status: None,
                    statement_id: None,
                    evidence_id: None,
                })))
            })
        }
    }

    #[test]
    fn billing_source_read_rejects_mismatched_id() {
        let port = WrongBillingSource;
        assert_eq!(
            run(port.get_billing_source("ai-2"))
                .expect("matching billing source id")
                .map(|row| row.id),
            Some("ai-2".to_owned())
        );
        let err = run(port.get_billing_source("ai-1"))
            .expect_err("mismatched billing source id must fail");
        assert_eq!(
            err,
            AdminError::Unavailable("billing source id mismatch".into())
        );
    }

    struct WrongBillingLine;

    impl AdminPort for WrongBillingLine {
        fn get_record<'a>(
            &'a self,
            _kind: RecordKind,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordDetail>> {
            Box::pin(async move {
                Ok(Some(RecordDetail::BillingLine(BillingLine {
                    id: "inv-1:9".into(),
                    invoice_id: "inv-1".into(),
                    description: "November hosting".into(),
                    amount_satang: 12500,
                    service_start: 1730000000000,
                    service_end: 1731000000000,
                    cost_id: None,
                    simulated: false,
                })))
            })
        }
    }

    #[test]
    fn billing_line_read_rejects_mismatched_id() {
        let port = WrongBillingLine;
        let err = run(port.get_billing_line("inv-1:0"))
            .expect_err("mismatched billing line id must fail");
        assert_eq!(
            err,
            AdminError::Unavailable("billing line id mismatch".into())
        );
    }

    struct WrongBillingCost;

    impl AdminPort for WrongBillingCost {
        fn get_record<'a>(
            &'a self,
            _kind: RecordKind,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordDetail>> {
            Box::pin(async move {
                Ok(Some(RecordDetail::BillingCost(BillingCost {
                    id: "bc-2".into(),
                    period_id: "per-1".into(),
                    category: "hosting".into(),
                    amount_satang: 12500,
                    service_start: 1730000000000,
                    service_end: 1731000000000,
                    note: "November hosting".into(),
                    simulated: false,
                    evidence_id: Some("ev-1".into()),
                    invoice_id: None,
                    original_invoice_id: None,
                })))
            })
        }
    }

    #[test]
    fn billing_cost_read_rejects_mismatched_id() {
        let port = WrongBillingCost;
        assert_eq!(
            run(port.get_billing_cost("bc-2"))
                .expect("matching billing cost id")
                .map(|row| row.id),
            Some("bc-2".to_owned())
        );
        let err = run(port.get_billing_cost("bc-1"))
            .expect_err("mismatched billing cost id must fail");
        assert_eq!(
            err,
            AdminError::Unavailable("billing cost id mismatch".into())
        );
    }

    #[test]
    fn billing_workspace_rejects_mismatched_context_holding() {
        let data = serde_json::json!({
            "sandbox": true,
            "now": 1733000000000_i64,
            "account": {
                "holding_id": "h001",
                "version": 7,
                "customer_id": null,
                "payment_mode": "manual",
                "consent_at": null,
                "setup_state": null,
                "card_json": null
            },
            "enrollment": null,
            "plans": [],
            "periods": [{
                "id": "per-1",
                "month": "2026-11",
                "start_at": 1730000000000_i64,
                "end_at": 1733000000000_i64,
                "plan_id": "standard",
                "plan_revision": 2,
                "support_satang": 9900,
                "costs_complete": false,
                "closed_at": null
            }],
            "costs": [{
                "id": "bc-1",
                "period_id": "per-1",
                "category": "hosting",
                "amount_satang": 12500,
                "service_start": 1730000000000_i64,
                "service_end": 1731000000000_i64,
                "note": "November hosting",
                "simulated": false,
                "evidence_id": "ev-1",
                "invoice_id": null,
                "original_invoice_id": null
            }],
            "invoices": [],
            "audit": [],
            "jobs": [],
            "legacy": null
        });
        let page = billing_workspace_of(&data, true, "h001").expect("matching billing holding");
        assert_eq!(page.costs.len(), 1);
        assert_eq!(page.costs[0].id, "bc-1");
        assert_eq!(
            billing_workspace_of(&data, true, "h999")
                .expect_err("mismatched billing holding must fail"),
            AdminError::Unavailable("billing workspace holding mismatch".into())
        );
        let root = serde_json::json!({
            "context": {"platform": true, "role": "platform_admin", "holdingId": "h001"}
        });
        assert_eq!(billing_context(&root), Some((true, "h001".to_owned())));
        let root = serde_json::json!({
            "context": {"platform": true, "role": "platform_admin"}
        });
        assert_eq!(billing_context(&root), None);
    }

    struct WrongBillingStatement;

    impl AdminPort for WrongBillingStatement {
        fn get_record<'a>(
            &'a self,
            _kind: RecordKind,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordDetail>> {
            Box::pin(async move {
                Ok(Some(RecordDetail::BillingStatement(BillingInvoice {
                    id: "inv-2".into(),
                    period_id: "per-1".into(),
                    kind: "main".into(),
                    status: "open".into(),
                    total_satang: 22400,
                    line_count: 2,
                    stripe_id: None,
                    has_hosted_url: false,
                    has_pdf_url: false,
                    due_at: None,
                    payment_state: Some("unpaid".into()),
                    created_at: 1730000000000,
                    original_invoice_id: None,
                })))
            })
        }
    }

    #[test]
    fn billing_statement_read_rejects_mismatched_id() {
        let port = WrongBillingStatement;
        assert_eq!(
            run(port.get_billing_statement("inv-2"))
                .expect("matching billing statement id")
                .map(|row| row.id),
            Some("inv-2".to_owned())
        );
        let err = run(port.get_billing_statement("inv-1"))
            .expect_err("mismatched billing statement id must fail");
        assert_eq!(
            err,
            AdminError::Unavailable("billing statement id mismatch".into())
        );
        assert_eq!(
            run(port.get_billing_statement(""))
                .expect_err("empty billing statement id must fail"),
            AdminError::Invalid("record id is required".into())
        );
    }

    #[test]
    fn billing_statement_record_binds_holding_and_permission() {
        fn workspace(period_id: &str) -> BillingWorkspace {
            BillingWorkspace {
                now: 0,
                account: Some(BillingAccount {
                    holding_id: "h1".into(),
                    version: 3,
                    customer_id: None,
                    payment_mode: "card".into(),
                    consent_at: None,
                    setup_state: None,
                    card_present: false,
                }),
                enrollment: None,
                plans: Vec::new(),
                periods: vec![BillingPeriod {
                    id: "p1".into(),
                    month: "2026-06".into(),
                    start_at: 0,
                    end_at: 1,
                    plan_id: "standard".into(),
                    plan_revision: 1,
                    support_satang: 0,
                    costs_complete: false,
                    closed_at: None,
                }],
                costs: Vec::new(),
                invoices: vec![BillingInvoice {
                    id: "i1".into(),
                    period_id: period_id.into(),
                    kind: "main".into(),
                    status: "open".into(),
                    total_satang: 100,
                    line_count: 1,
                    stripe_id: None,
                    has_hosted_url: false,
                    has_pdf_url: false,
                    due_at: None,
                    payment_state: None,
                    created_at: 0,
                    original_invoice_id: None,
                }],
                audit: Vec::new(),
                jobs: Vec::new(),
                legacy: None,
                can_manage: false,
            }
        }
        let auditor = Access {
            manage_erpx_access: true,
            role: Some("platform_auditor".into()),
            ..Access::none()
        };
        let page = workspace("p1");
        let got = billing_statement_record(&page, &auditor, "h1", "i1", "overview")
            .expect("matching billing statement holding");
        assert_eq!(got.invoice.id, "i1");
        assert_eq!(got.holding_id, "h1");
        assert!(!got.can_manage);
        assert_eq!(
            billing_statement_record(&page, &Access::none(), "h1", "i1", "overview"),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            billing_statement_record(
                &page,
                &Access {
                    manage_erpx_access: true,
                    ..Access::none()
                },
                "h1",
                "i1",
                "overview",
            ),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            billing_statement_record(
                &page,
                &Access {
                    role: Some("platform_admin".into()),
                    ..Access::none()
                },
                "h1",
                "i1",
                "overview",
            ),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            billing_statement_record(&page, &auditor, "h1", "i1", "history"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            billing_statement_record(&page, &auditor, "", "i1", "overview"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            billing_statement_record(&page, &auditor, "h1", "", "overview"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            billing_statement_record(&page, &auditor, "h2", "i1", "overview"),
            Err(AdminError::Unavailable(
                "billing workspace holding mismatch".into()
            ))
        );
        assert_eq!(
            billing_statement_record(&page, &auditor, "h1", "i9", "overview"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            billing_statement_record(&workspace("p9"), &auditor, "h1", "i1", "overview"),
            Err(AdminError::Unavailable(
                "malformed billing invoice row".into()
            ))
        );
    }

    #[test]
    fn billing_cost_record_binds_holding_and_permission() {
        fn workspace(period_id: &str) -> BillingWorkspace {
            BillingWorkspace {
                now: 0,
                account: Some(BillingAccount {
                    holding_id: "h1".into(),
                    version: 3,
                    customer_id: None,
                    payment_mode: "card".into(),
                    consent_at: None,
                    setup_state: None,
                    card_present: false,
                }),
                enrollment: None,
                plans: Vec::new(),
                periods: vec![BillingPeriod {
                    id: "p1".into(),
                    month: "2026-06".into(),
                    start_at: 0,
                    end_at: 1,
                    plan_id: "standard".into(),
                    plan_revision: 1,
                    support_satang: 0,
                    costs_complete: false,
                    closed_at: None,
                }],
                costs: vec![BillingCost {
                    id: "c1".into(),
                    period_id: period_id.into(),
                    category: "hosting".into(),
                    amount_satang: 100,
                    service_start: 0,
                    service_end: 1,
                    note: String::new(),
                    simulated: false,
                    evidence_id: None,
                    invoice_id: None,
                    original_invoice_id: None,
                }],
                invoices: Vec::new(),
                audit: Vec::new(),
                jobs: Vec::new(),
                legacy: None,
                can_manage: false,
            }
        }
        let auditor = Access {
            manage_erpx_access: true,
            role: Some("platform_auditor".into()),
            ..Access::none()
        };
        let page = workspace("p1");
        let got = billing_cost_record(&page, &auditor, "h1", "c1", "overview")
            .expect("matching billing cost holding");
        assert_eq!(got.cost.id, "c1");
        assert_eq!(got.holding_id, "h1");
        assert!(!got.can_manage);
        assert_eq!(
            billing_cost_record(&page, &Access::none(), "h1", "c1", "overview"),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            billing_cost_record(
                &page,
                &Access {
                    manage_erpx_access: true,
                    ..Access::none()
                },
                "h1",
                "c1",
                "overview",
            ),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            billing_cost_record(
                &page,
                &Access {
                    role: Some("platform_admin".into()),
                    ..Access::none()
                },
                "h1",
                "c1",
                "overview",
            ),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            billing_cost_record(&page, &auditor, "h1", "c1", "history"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            billing_cost_record(&page, &auditor, "", "c1", "overview"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            billing_cost_record(&page, &auditor, "h1", "", "overview"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            billing_cost_record(&page, &auditor, "h2", "c1", "overview"),
            Err(AdminError::Unavailable(
                "billing workspace holding mismatch".into()
            ))
        );
        assert_eq!(
            billing_cost_record(&page, &auditor, "h1", "c9", "overview"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            billing_cost_record(&workspace("p9"), &auditor, "h1", "c1", "overview"),
            Err(AdminError::Unavailable(
                "malformed billing cost row".into()
            ))
        );
    }

    struct FixedIamAssignment;

    impl AdminPort for FixedIamAssignment {
        fn get_record<'a>(
            &'a self,
            _kind: RecordKind,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordDetail>> {
            Box::pin(async move {
                Ok(Some(RecordDetail::IamAssignment(IamAssignment {
                    id: "iam-asg-1".into(),
                    user_id: "u-target".into(),
                    role: "employee".into(),
                    company_id: "co1".into(),
                    branch_id: None,
                    valid_from: 1730000000000,
                    valid_until: 1730003600000,
                    revoked_at: None,
                    version: 1,
                    scope_kind: "holding".into(),
                    scope_node_id: None,
                    source: "manual".into(),
                    active: true,
                })))
            })
        }
    }

    #[test]
    fn iam_assignment_read_rejects_mismatched_id() {
        let port = FixedIamAssignment;
        assert_eq!(
            run(port.get_iam_assignment("iam-asg-1"))
                .expect("matching iam assignment id")
                .map(|row| row.id),
            Some("iam-asg-1".to_owned())
        );
        let err = run(port.get_iam_assignment("iam-asg-2"))
            .expect_err("mismatched iam assignment id must fail");
        assert_eq!(
            err,
            AdminError::Unavailable("iam assignment id mismatch".into())
        );
    }

    const IAM_ACTOR_BODY: &str = r#"{"data":{"assignments":[{"id":"a1","user_id":"u1","role":"employee","company_id":"co1","modules_json":"[]","branch_id":null,"valid_from":0,"valid_until":1,"revoked_at":null,"version":1,"scope_kind":"holding","scope_node_id":null,"source":"manual","active":true,"parent_id":null,"source_id":null,"identity_status":null,"login_policy":null,"person_id":null,"connection_id":null,"mapping_connection_id":null,"group_name":null,"identity_version":null,"observed_at":null,"directory_enabled":null}],"roles":[],"evaluatedAt":0,"currentAssignmentId":"asg1","currentUserId":"u1","scopeKind":"holding","scopeNodeId":null},"context":{}}"#;

    #[test]
    fn iam_workspace_read_rejects_mismatched_actor_context() {
        let mismatch =
            AdminError::Unavailable("iam assignment actor mismatch".into());
        let allowed = http_get(GetRec::new(200, IAM_ACTOR_BODY))
            .with_context(usage_ctx())
            .with_context_user("u1");
        assert_eq!(
            run(allowed.get_iam_assignment("a1"))
                .expect("matching actor context")
                .map(|row| row.id),
            Some("a1".to_owned())
        );
        let wrong_assignment = http_get(GetRec::new(200, IAM_ACTOR_BODY))
            .with_context(
                Context::new("co1", "asg-other", 7, 3, None, None).expect("context"),
            )
            .with_context_user("u1");
        assert_eq!(
            run(wrong_assignment.get_iam_assignment("a1"))
                .expect_err("foreign assignment context must fail"),
            mismatch
        );
        let wrong_user = http_get(GetRec::new(200, IAM_ACTOR_BODY))
            .with_context(usage_ctx())
            .with_context_user("u-other");
        assert_eq!(
            run(wrong_user.get_record(RecordKind::IamAssignment, "a1"))
                .expect_err("foreign user context must fail"),
            mismatch
        );
        let malformed = IAM_ACTOR_BODY.replace(r#""currentUserId":"u1","#, "");
        assert_ne!(malformed, IAM_ACTOR_BODY);
        let broken = http_get(GetRec::new(200, &malformed))
            .with_context(usage_ctx())
            .with_context_user("u1");
        assert_eq!(
            run(broken.get_iam_assignment("a1"))
                .expect_err("missing actor context must fail"),
            AdminError::Unavailable("malformed iam assignment workspace".into())
        );
        let no_user = http_get(GetRec::new(200, IAM_ACTOR_BODY)).with_context(usage_ctx());
        assert_eq!(
            run(no_user.get_iam_assignment("a1"))
                .expect_err("assignment context without user must fail closed"),
            mismatch
        );
        let permissive = IAM_ACTOR_BODY.replace(
            r#""context":{}"#,
            r#""context":{"permissions":["iam.read"],"role":"it_admin"}"#,
        );
        assert_ne!(permissive, IAM_ACTOR_BODY);
        let granted = http_get(GetRec::new(200, &permissive))
            .with_context(usage_ctx())
            .with_context_user("u1");
        run(granted.get_iam_workspace()).expect("matching actor workspace");
        assert!(run(granted.access()).expect("access").iam_read);
        let foreign = http_get(GetRec::new(200, &permissive))
            .with_context(usage_ctx())
            .with_context_user("u-other");
        assert_eq!(
            run(foreign.get_iam_workspace()).expect_err("foreign actor workspace must fail"),
            mismatch
        );
        assert_eq!(run(foreign.access()).expect("access"), Access::none());
        let unpinned = http_get(GetRec::new(200, &permissive)).with_context(usage_ctx());
        assert_eq!(
            run(unpinned.get_iam_workspace())
                .expect_err("userless actor workspace must fail closed"),
            mismatch
        );
        assert_eq!(run(unpinned.access()).expect("access"), Access::none());
    }

    fn admin_entry_key(company_id: &str, target: &str) -> String {
        format!(
            "https://admin.example.test/sso/start?next=%2Fadmin%2Flaunch%3FcompanyId%3D{}%26next%3D{}",
            company_id,
            target.replace('/', "%252F")
        )
    }

    fn admin_entry_scoped_row(
        scope: Value,
        company_id: &str,
        management: bool,
        target: &str,
        key: &str,
    ) -> Value {
        serde_json::json!({
            "key": key,
            "label": "Acme Group · Acme Co · Acme Co · Administration",
            "kind": "admin",
            "holding": "Acme Group",
            "company": "Acme Co",
            "workspace": "Acme Co",
            "branch": null,
            "scope": scope,
            "purchasePurpose": null,
            "sourceRecord": false,
            "management": management,
            "productId": "admin",
            "companyId": company_id,
            "target": target
        })
    }

    fn admin_entry_row(
        holding_slug: &str,
        company_id: &str,
        management: bool,
        target: &str,
        key: &str,
    ) -> Value {
        admin_entry_scoped_row(
            serde_json::json!({"kind": "holding", "holdingSlug": holding_slug}),
            company_id,
            management,
            target,
            key,
        )
    }

    fn admin_entry_body(rows: Vec<Value>) -> String {
        serde_json::json!({
            "data": {
                "user": {"id": "u-1", "name": "N", "email": "n@example.test"},
                "workspaces": rows,
                "workspace": null,
                "roles": [],
                "revision": 0,
                "provider": null
            },
            "context": {}
        })
        .to_string()
    }

    #[test]
    fn admin_entry_choices_reads_switcher_context_admin_workspaces() {
        let rows = vec![
            admin_entry_row(
                "acme",
                "co1",
                false,
                "/holdings/acme/administration",
                &admin_entry_key("co1", "/holdings/acme/administration"),
            ),
            admin_entry_row(
                "erpx",
                "co1",
                true,
                "/holdings/erpx/erpx-management",
                &admin_entry_key("co1", "/holdings/erpx/erpx-management"),
            ),
            admin_entry_scoped_row(
                serde_json::json!({"kind": "branch", "holdingSlug": "acme", "branchSlug": "hq"}),
                "co1",
                false,
                "/holdings/acme/branches/hq/administration",
                &admin_entry_key("co1", "/holdings/acme/branches/hq/administration"),
            ),
            admin_entry_scoped_row(
                serde_json::json!({"kind": "department", "holdingSlug": "acme", "branchSlug": "hq", "departmentSlug": "counter-1"}),
                "co1",
                false,
                "/holdings/acme/branches/hq/departments/counter-1/administration",
                &admin_entry_key(
                    "co1",
                    "/holdings/acme/branches/hq/departments/counter-1/administration",
                ),
            ),
            admin_entry_scoped_row(
                serde_json::json!({"kind": "department", "holdingSlug": "acme", "departmentSlug": "counter-1"}),
                "co1",
                false,
                "/holdings/acme/departments/counter-1/administration",
                &admin_entry_key("co1", "/holdings/acme/departments/counter-1/administration"),
            ),
            serde_json::json!({
                "key": "/holdings/acme/sales",
                "kind": "work",
                "scope": {"kind": "holding", "holdingSlug": "acme"},
                "management": false,
                "productId": "sales",
                "companyId": "co1",
                "target": "/holdings/acme/sales"
            }),
        ];
        let rec = GetRec::new(200, &admin_entry_body(rows));
        let port = http_get(rec.clone()).with_context_user("u-1");
        let got = run(port.get_admin_entry_choices()).expect("admin entry choices");
        assert_eq!(
            got,
            vec![
                AdminEntryChoice {
                    key: admin_entry_key("co1", "/holdings/acme/administration"),
                    label: "Acme Group · Acme Co · Acme Co · Administration".into(),
                    holding: "Acme Group".into(),
                    company: "Acme Co".into(),
                    workspace: "Acme Co".into(),
                    holding_slug: "acme".into(),
                    branch_slug: None,
                    department_slug: None,
                    company_id: "co1".into(),
                    management: false,
                    target: "/holdings/acme/administration".into(),
                },
                AdminEntryChoice {
                    key: admin_entry_key("co1", "/holdings/erpx/erpx-management"),
                    label: "Acme Group · Acme Co · Acme Co · Administration".into(),
                    holding: "Acme Group".into(),
                    company: "Acme Co".into(),
                    workspace: "Acme Co".into(),
                    holding_slug: "erpx".into(),
                    branch_slug: None,
                    department_slug: None,
                    company_id: "co1".into(),
                    management: true,
                    target: "/holdings/erpx/erpx-management".into(),
                },
                AdminEntryChoice {
                    key: admin_entry_key("co1", "/holdings/acme/branches/hq/administration"),
                    label: "Acme Group · Acme Co · Acme Co · Administration".into(),
                    holding: "Acme Group".into(),
                    company: "Acme Co".into(),
                    workspace: "Acme Co".into(),
                    holding_slug: "acme".into(),
                    branch_slug: Some("hq".into()),
                    department_slug: None,
                    company_id: "co1".into(),
                    management: false,
                    target: "/holdings/acme/branches/hq/administration".into(),
                },
                AdminEntryChoice {
                    key: admin_entry_key(
                        "co1",
                        "/holdings/acme/branches/hq/departments/counter-1/administration"
                    ),
                    label: "Acme Group · Acme Co · Acme Co · Administration".into(),
                    holding: "Acme Group".into(),
                    company: "Acme Co".into(),
                    workspace: "Acme Co".into(),
                    holding_slug: "acme".into(),
                    branch_slug: Some("hq".into()),
                    department_slug: Some("counter-1".into()),
                    company_id: "co1".into(),
                    management: false,
                    target: "/holdings/acme/branches/hq/departments/counter-1/administration"
                        .into(),
                },
                AdminEntryChoice {
                    key: admin_entry_key(
                        "co1",
                        "/holdings/acme/departments/counter-1/administration"
                    ),
                    label: "Acme Group · Acme Co · Acme Co · Administration".into(),
                    holding: "Acme Group".into(),
                    company: "Acme Co".into(),
                    workspace: "Acme Co".into(),
                    holding_slug: "acme".into(),
                    branch_slug: None,
                    department_slug: Some("counter-1".into()),
                    company_id: "co1".into(),
                    management: false,
                    target: "/holdings/acme/departments/counter-1/administration".into(),
                },
            ]
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/account/switcher-context"
        );
    }

    #[test]
    fn admin_entry_choices_maps_anonymous_mismatch_and_malformed_rows() {
        let malformed = AdminError::Unavailable("malformed admin entry choices".into());
        let signed_out = http_get(GetRec::new(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
        ))
        .with_context_user("u-1");
        assert_eq!(
            run(signed_out.get_admin_entry_choices()),
            Err(AdminError::Unauthorized)
        );
        let body = admin_entry_body(vec![admin_entry_row(
            "acme",
            "co1",
            false,
            "/holdings/acme/administration",
            "/admin/launch?companyId=co1&next=%2Fholdings%2Facme%2Fadministration",
        )]);
        let anonymous = http_get(GetRec::new(200, &body));
        assert_eq!(
            run(anonymous.get_admin_entry_choices()),
            Err(AdminError::Invalid(
                "Authenticated user context is required for admin entry choices.".into()
            ))
        );
        let mismatched = http_get(GetRec::new(200, &body)).with_context_user("u-2");
        assert_eq!(
            run(mismatched.get_admin_entry_choices()),
            Err(AdminError::Unavailable(
                "admin entry user mismatch".into()
            ))
        );
        let crossed = admin_entry_body(vec![admin_entry_row(
            "acme",
            "co1",
            true,
            "/holdings/acme/administration",
            "/admin/launch?companyId=co1&next=%2Fholdings%2Facme%2Fadministration",
        )]);
        let crossed_port = http_get(GetRec::new(200, &crossed)).with_context_user("u-1");
        assert_eq!(
            run(crossed_port.get_admin_entry_choices()),
            Err(malformed.clone())
        );
        let crossed_slug = admin_entry_body(vec![admin_entry_row(
            "acme",
            "co1",
            true,
            "/holdings/acme/erpx-management",
            &admin_entry_key("co1", "/holdings/acme/erpx-management"),
        )]);
        let crossed_slug_port =
            http_get(GetRec::new(200, &crossed_slug)).with_context_user("u-1");
        assert_eq!(
            run(crossed_slug_port.get_admin_entry_choices()),
            Err(malformed.clone())
        );
        let branch_management = admin_entry_body(vec![admin_entry_scoped_row(
            serde_json::json!({"kind": "branch", "holdingSlug": "erpx", "branchSlug": "hq"}),
            "co1",
            true,
            "/holdings/erpx/branches/hq/erpx-management",
            &admin_entry_key("co1", "/holdings/erpx/branches/hq/erpx-management"),
        )]);
        let branch_management_port =
            http_get(GetRec::new(200, &branch_management)).with_context_user("u-1");
        assert_eq!(
            run(branch_management_port.get_admin_entry_choices()),
            Err(malformed.clone())
        );
        let key_company = admin_entry_body(vec![admin_entry_row(
            "acme",
            "co1",
            false,
            "/holdings/acme/administration",
            &admin_entry_key("co2", "/holdings/acme/administration"),
        )]);
        let key_company_port =
            http_get(GetRec::new(200, &key_company)).with_context_user("u-1");
        assert_eq!(
            run(key_company_port.get_admin_entry_choices()),
            Err(malformed.clone())
        );
        let key_next = admin_entry_body(vec![admin_entry_row(
            "acme",
            "co1",
            false,
            "/holdings/acme/administration",
            &admin_entry_key("co1", "/holdings/acme/administration/users"),
        )]);
        let key_next_port = http_get(GetRec::new(200, &key_next)).with_context_user("u-1");
        assert_eq!(
            run(key_next_port.get_admin_entry_choices()),
            Err(malformed.clone())
        );
        let userinfo_key = admin_entry_key("co1", "/holdings/acme/administration").replacen(
            "https://admin.example.test",
            "https://admin.example.test@evil.example.test",
            1,
        );
        let userinfo = admin_entry_body(vec![admin_entry_row(
            "acme",
            "co1",
            false,
            "/holdings/acme/administration",
            &userinfo_key,
        )]);
        let userinfo_port = http_get(GetRec::new(200, &userinfo)).with_context_user("u-1");
        assert_eq!(
            run(userinfo_port.get_admin_entry_choices()),
            Err(malformed.clone())
        );
        let unsafe_targets = [
            (
                "/holdings/acme/administration/us ers",
                "https://admin.example.test/sso/start?next=%2Fadmin%2Flaunch%3FcompanyId%3Dco1%26next%3D%2Fholdings%2Facme%2Fadministration%2Fus%20ers",
            ),
            (
                "/holdings/acme/administration/\\users",
                "https://admin.example.test/sso/start?next=%2Fadmin%2Flaunch%3FcompanyId%3Dco1%26next%3D%2Fholdings%2Facme%2Fadministration%2F%5Cusers",
            ),
            (
                "/holdings/acme/administration/a%2fb",
                "https://admin.example.test/sso/start?next=%2Fadmin%2Flaunch%3FcompanyId%3Dco1%26next%3D%2Fholdings%2Facme%2Fadministration%2Fa%252fb",
            ),
        ];
        for (target, key) in unsafe_targets {
            let body = admin_entry_body(vec![admin_entry_row("acme", "co1", false, target, key)]);
            let port = http_get(GetRec::new(200, &body)).with_context_user("u-1");
            assert_eq!(
                run(port.get_admin_entry_choices()),
                Err(malformed.clone()),
                "unsafe admin entry target {target} must fail"
            );
        }
        let long_company = "c".repeat(129);
        let long_body = admin_entry_body(vec![admin_entry_row(
            "acme",
            &long_company,
            false,
            "/holdings/acme/administration",
            &admin_entry_key(&long_company, "/holdings/acme/administration"),
        )]);
        let long_port = http_get(GetRec::new(200, &long_body)).with_context_user("u-1");
        assert_eq!(
            run(long_port.get_admin_entry_choices()),
            Err(malformed.clone())
        );
        let dup_row = admin_entry_row(
            "acme",
            "co1",
            false,
            "/holdings/acme/administration",
            &admin_entry_key("co1", "/holdings/acme/administration"),
        );
        let dup = admin_entry_body(vec![dup_row.clone(), dup_row]);
        let dup_port = http_get(GetRec::new(200, &dup)).with_context_user("u-1");
        assert_eq!(
            run(dup_port.get_admin_entry_choices()),
            Err(malformed)
        );
        let empty = http_get(GetRec::new(200, &admin_entry_body(vec![]))).with_context_user("u-1");
        assert_eq!(
            run(empty.get_admin_entry_choices()),
            Ok(Vec::<AdminEntryChoice>::new())
        );
    }

    fn role_header_values(headers: &[(String, String)], name: &str) -> Vec<String> {
        headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
            .collect()
    }

    #[test]
    fn work_role_choices_reads_active_assignments_for_requested_company() {
        let body = r#"{"data":{"valid":true,"revision":7,"assignmentVersion":2,"assignmentId":"a1","companyId":"co1","userId":"u1","options":[{"id":"a1","version":2,"role":"it_admin","companyId":"co1","branchId":null,"modules":["identity_access"],"scopeKind":"holding","scopeNodeId":null,"label":"IT Admin","validUntil":9999999999999,"branchSlug":null,"departmentSlug":null,"href":"/holdings/acme/administration"},{"id":"a9","version":1,"role":"purchaser","companyId":"co2","branchId":null,"modules":[],"scopeKind":"holding","scopeNodeId":null,"label":"Foreign role","validUntil":9999999999999,"branchSlug":null,"departmentSlug":null,"href":"/holdings/acme/administration"},{"id":"a2","version":1,"role":"clerk","companyId":"co1","branchId":null,"modules":[],"scopeKind":"branch","scopeNodeId":null,"label":" ","validUntil":9999999999999,"branchSlug":"main","departmentSlug":null,"href":"https://evil.example/home"}]}}"#;
        let rec = GetRec::new(200, body);
        let port = http_get(rec.clone()).with_context(
            Context::new("co-old", "as-old", 1, 1, None, None).expect("stale context"),
        );
        let choices = run(port.work_role_choices("co1")).expect("work role choices");
        assert_eq!(choices.company_id, "co1");
        assert_eq!(choices.revision, 7);
        assert_eq!(choices.selected_id.as_deref(), Some("a1"));
        assert_eq!(choices.selected_version, Some(2));
        assert!(choices.valid);
        let good = WorkRoleOption {
            assignment_id: "a1".to_owned(),
            assignment_version: 2,
            label: "IT Admin".to_owned(),
            role: "it_admin".to_owned(),
            href: "/holdings/acme/administration".to_owned(),
        };
        assert_eq!(work_role_visible(&choices, "co1"), vec![good]);
        assert!(work_role_visible(&choices, "co-old").is_empty());
        assert!(work_role_visible(&choices, "co2").is_empty());
        assert!(work_role_pick_valid(&choices, "co1", "a1", 2, 7));
        assert!(!work_role_pick_valid(&choices, "co1", "a1", 1, 7));
        assert!(!work_role_pick_valid(&choices, "co1", "a1", 2, 6));
        assert!(!work_role_pick_valid(&choices, "co1", "a9", 1, 7));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/assignments/active"
        );
        assert_eq!(
            role_header_values(&calls[0].2, "x-erpx-context-company"),
            vec!["co1"]
        );
        assert_eq!(
            role_header_values(&calls[0].2, "x-erpx-requested-company"),
            vec!["co1"]
        );
        assert!(role_header_values(&calls[0].2, "x-erpx-context-assignment").is_empty());
        assert!(role_header_values(&calls[0].2, "x-erpx-context-revision").is_empty());
    }

    #[test]
    fn work_role_choices_maps_errors_and_rejects_incoherent_payloads() {
        let malformed = AdminError::Unavailable("malformed work role choices".into());
        let signed_out = http_get(GetRec::new(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
        ));
        assert_eq!(
            run(signed_out.work_role_choices("co1")),
            Err(AdminError::Unauthorized)
        );
        let denied = http_get(GetRec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"no role"}}"#,
        ));
        assert_eq!(
            run(denied.work_role_choices("co1")),
            Err(AdminError::Forbidden)
        );
        let missing = http_get(GetRec::new(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"missing"}}"#,
        ));
        assert_eq!(
            run(missing.work_role_choices("co1")),
            Err(AdminError::NotFound)
        );
        for body in [
            r#"{"data":{"valid":true,"revision":1,"assignmentVersion":null,"assignmentId":null,"companyId":"co2","userId":"u1","options":[]}}"#,
            r#"{"data":{"valid":true,"revision":1,"assignmentVersion":null,"assignmentId":null,"companyId":"co1","userId":"u1","options":[{"id":"a1","version":1,"role":"clerk","label":"Clerk"}]}}"#,
            r#"{"data":{"valid":true,"revision":7,"assignmentVersion":1,"assignmentId":"a9","companyId":"co1","options":[{"id":"a1","version":2,"role":"clerk","companyId":"co1","label":"Clerk","href":"/holdings/acme/administration"}]}}"#,
            r#"{"data":{"valid":true,"revision":7,"assignmentVersion":2,"assignmentId":"a1","companyId":"co1","options":[{"id":"a1","version":2,"role":"clerk","companyId":"co1","label":"Clerk","href":"/holdings/acme/administration"},{"id":"a1","version":2,"role":"clerk","companyId":"co1","label":"Clerk","href":"/holdings/acme/administration"}]}}"#,
            r#"{"data":{"valid":false,"revision":7,"assignmentVersion":2,"assignmentId":"a1","companyId":"co1","options":[{"id":"a1","version":2,"role":"clerk","companyId":"co1","label":"Clerk","href":"/holdings/acme/administration"}]}}"#,
            r#"{"data":{"valid":true,"revision":-1,"assignmentVersion":2,"assignmentId":"a1","companyId":"co1","options":[{"id":"a1","version":2,"role":"clerk","companyId":"co1","label":"Clerk","href":"/holdings/acme/administration"}]}}"#,
        ] {
            let port = http_get(GetRec::new(200, body));
            assert_eq!(
                run(port.work_role_choices("co1")),
                Err(malformed.clone()),
                "incoherent choices must fail: {body}"
            );
        }
        let blank_rec = GetRec::new(200, "{}");
        let blank = http_get(blank_rec.clone());
        assert_eq!(
            run(blank.work_role_choices("")),
            Err(AdminError::Invalid("company id is required".into()))
        );
        assert!(blank_rec.calls().is_empty());
        let unselected = http_get(GetRec::new(
            200,
            r#"{"data":{"valid":false,"revision":7,"assignmentVersion":null,"assignmentId":null,"companyId":"co1","options":[{"id":"a1","version":2,"role":"clerk","companyId":"co1","label":"Clerk","href":"/holdings/acme/administration"}]}}"#,
        ));
        let choices = run(unselected.work_role_choices("co1")).expect("unselected choices");
        assert_eq!(choices.selected_id, None);
        assert_eq!(choices.selected_version, None);
    }

    #[test]
    fn work_role_choices_never_offer_product_or_denied_admin_hrefs() {
        let opt = |id: &str, href: &str| {
            format!(
                "{{\"id\":\"{id}\",\"version\":1,\"role\":\"clerk\",\"companyId\":\"co1\",\"label\":\"{id}\",\"href\":\"{href}\"}}"
            )
        };
        let body = format!(
            "{{\"data\":{{\"valid\":true,\"revision\":7,\"assignmentVersion\":1,\"assignmentId\":\"a_prod\",\"companyId\":\"co1\",\"options\":[{}]}}}}",
            [
                opt("a_prod", "/holdings/acme/home"),
                opt("a_admin", "/holdings/acme/administration/technology"),
                opt("a_branch", "/holdings/acme/branches/main/administration"),
                opt("a_dept", "/holdings/acme/departments/ops/administration"),
                opt("a_mgmt", "/holdings/erpx/erpx-management"),
                opt("a_mgmt_branch", "/holdings/erpx/branches/main/erpx-management"),
                opt("a_mgmt_other", "/holdings/acme/erpx-management"),
                opt("a_branch_home", "/holdings/acme/branches/main/home"),
            ]
            .join(",")
        );
        let port = http_get(GetRec::new(200, &body));
        let choices = run(port.work_role_choices("co1")).expect("filtered choices");
        assert!(!choices.valid);
        assert_eq!(choices.selected_id, None);
        assert_eq!(choices.selected_version, None);
        let visible = work_role_visible(&choices, "co1");
        let ids: Vec<&str> = visible
            .iter()
            .map(|option| option.assignment_id.as_str())
            .collect();
        assert_eq!(ids, vec!["a_admin", "a_branch", "a_dept", "a_mgmt"]);
        assert!(!work_role_pick_valid(&choices, "co1", "a_prod", 1, 7));
        assert!(!work_role_pick_valid(&choices, "co1", "a_mgmt_branch", 1, 7));
        assert!(work_role_pick_valid(&choices, "co1", "a_admin", 1, 7));
        let malformed = AdminError::Unavailable("malformed work role selection".into());
        for body in [
            r#"{"data":{"assignmentId":"a1","revision":8,"href":"/holdings/acme/administration","companyId":"co1","appliesToWorkspace":false}}"#,
            r#"{"data":{"assignmentId":"a1","revision":8,"href":"/holdings/acme/administration","companyId":"co1"}}"#,
            r#"{"data":{"assignmentId":"a1","revision":8,"href":"/holdings/acme/home","companyId":"co1","appliesToWorkspace":true}}"#,
        ] {
            let port = http(Rec::posting(200, body));
            assert_eq!(
                run(port.select_work_role("co1", "a1", 2, 7)),
                Err(malformed.clone()),
                "denied selection must fail: {body}"
            );
        }
    }

    #[test]
    fn select_work_role_posts_cas_pick_and_maps_stale_conflict() {
        let rec = Rec::posting(
            200,
            r#"{"data":{"assignmentId":"a1","revision":8,"href":"/holdings/acme/administration","companyId":"co1","userId":"u1","appliesToWorkspace":true}}"#,
        );
        let port = http(rec.clone()).with_context(
            Context::new("co-old", "as-old", 1, 1, None, None).expect("stale context"),
        );
        let selected = run(port.select_work_role("co1", "a1", 2, 7)).expect("selected work role");
        assert_eq!(
            selected,
            WorkRoleSelected {
                assignment_id: "a1".to_owned(),
                revision: 8,
                href: "/holdings/acme/administration".to_owned(),
                company_id: "co1".to_owned(),
            }
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/assignments/active"
        );
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].0).expect("request body"),
            serde_json::json!({"assignmentId":"a1","assignmentVersion":2,"revision":7})
        );
        assert_eq!(
            role_header_values(&calls[0].2, "content-type"),
            vec!["application/json"]
        );
        assert_eq!(
            role_header_values(&calls[0].2, "origin"),
            vec!["http://127.0.0.1:4100"]
        );
        assert_eq!(
            role_header_values(&calls[0].2, "x-erpx-context-company"),
            vec!["co1"]
        );
        assert_eq!(
            role_header_values(&calls[0].2, "x-erpx-requested-company"),
            vec!["co1"]
        );
        assert!(role_header_values(&calls[0].2, "x-erpx-context-assignment").is_empty());
        assert!(role_header_values(&calls[0].2, "idempotency-key").is_empty());
        drop(calls);
        let stale = http(Rec::posting(
            409,
            r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#,
        ));
        assert!(matches!(
            run(stale.select_work_role("co1", "a1", 2, 7)).expect_err("stale pick"),
            AdminError::Conflict(_)
        ));
        let foreign = http(Rec::posting(
            200,
            r#"{"data":{"assignmentId":"a1","revision":8,"href":"/holdings/acme/administration","companyId":"co2","userId":"u1","appliesToWorkspace":true}}"#,
        ));
        assert_eq!(
            run(foreign.select_work_role("co1", "a1", 2, 7)).expect_err("foreign select"),
            AdminError::Unavailable("malformed work role selection".into())
        );
        let invalid_rec = Rec::posting(200, "{}");
        for (company, assignment, version, revision) in [
            ("", "a1", 2, 7),
            ("co1", "", 2, 7),
            ("co1", "a1", 0, 7),
            ("co1", "a1", 2, -1),
        ] {
            let invalid = http(invalid_rec.clone());
            assert_eq!(
                run(invalid.select_work_role(company, assignment, version, revision))
                    .expect_err("invalid pick"),
                AdminError::Invalid("invalid work role selection".into())
            );
        }
        assert!(invalid_rec.calls().is_empty());
    }

    #[test]
    fn iam_role_save_rejects_wrong_review_id() {
        let draft = IamRoleDraft {
            id: None,
            name: "Field coordinators".into(),
            expected_version: 0,
            permissions: vec!["people.read".into()],
            grantable_permissions: vec![],
            scopes: vec!["holding".into()],
            reason: "Field coordinators need people reads".into(),
        };
        let wrong = r#"{"data":{"id":"iam-review-other","status":"pending","message":"Submitted for independent review.","roleId":"custom_fields","revision":1,"affected":[]}}"#;
        let port = http(Rec::posting(200, wrong));
        assert_eq!(
            run(port.save_iam_role(&draft, "role-save-key-1"))
                .expect_err("wrong review id must fail"),
            AdminError::Unavailable("iam role save review mismatch".into())
        );
        let right = r#"{"data":{"id":"iam-review-role-save-key-1","status":"pending","message":"Submitted for independent review.","roleId":"custom_fields","revision":1,"affected":[]}}"#;
        let port = http(Rec::posting(200, right));
        assert_eq!(
            run(port.save_iam_role(&draft, "role-save-key-1")).expect("role save"),
            IamRoleSaveReceipt {
                review_id: "iam-review-role-save-key-1".into(),
                role_id: "custom_fields".into(),
                revision: 1,
            }
        );
    }

    #[test]
    fn iam_role_save_accepts_wide_affected_set() {
        let draft = IamRoleDraft {
            id: None,
            name: "Field coordinators".into(),
            expected_version: 0,
            permissions: vec!["people.read".into()],
            grantable_permissions: vec![],
            scopes: vec!["holding".into()],
            reason: "Field coordinators need people reads".into(),
        };
        let affected = (0..=IAM_ROLE_PERMISSION_LIMIT)
            .map(|n| format!("u{n}"))
            .collect::<Vec<_>>();
        let body = serde_json::json!({
            "data": {
                "id": "iam-review-role-save-key-1",
                "status": "pending",
                "message": "Submitted for independent review.",
                "roleId": "custom_fields",
                "revision": 1,
                "affected": affected,
            }
        })
        .to_string();
        let port = http(Rec::posting(200, &body));
        assert_eq!(
            run(port.save_iam_role(&draft, "role-save-key-1")).expect("wide affected save"),
            IamRoleSaveReceipt {
                review_id: "iam-review-role-save-key-1".into(),
                role_id: "custom_fields".into(),
                revision: 1,
            }
        );
        let bad = serde_json::json!({
            "data": {
                "id": "iam-review-role-save-key-1",
                "status": "pending",
                "message": "Submitted for independent review.",
                "roleId": "custom_fields",
                "revision": 1,
                "affected": ["u1", 7],
            }
        })
        .to_string();
        let port = http(Rec::posting(200, &bad));
        assert_eq!(
            run(port.save_iam_role(&draft, "role-save-key-1"))
                .expect_err("non-string affected must fail"),
            AdminError::Unavailable("malformed iam role save receipt".into())
        );
    }

    #[test]
    fn brand_record_binds_tenant_section_and_permission() {
        fn identity() -> BrandIdentity {
            BrandIdentity {
                short_name: "Acme".into(),
                tagline: "Tag".into(),
                accent_color: "#ffffff".into(),
                logo_publication_id: None,
            }
        }
        fn workspace(company_id: &str, can_manage: bool) -> BrandWorkspace {
            BrandWorkspace {
                drafts: vec![BrandDraft {
                    id: "d1".into(),
                    company_id: company_id.into(),
                    based_revision: 0,
                    identity: identity(),
                    status: "draft".into(),
                    version: 1,
                    created_by: "u1".into(),
                    updated_by: "u1".into(),
                    created_at: 1,
                    updated_at: 1,
                }],
                versions: vec![BrandVersion {
                    id: "v1".into(),
                    company_id: company_id.into(),
                    revision: 1,
                    identity: identity(),
                    draft_id: "d1".into(),
                    draft_version: 1,
                    created_by: "u1".into(),
                    published_by: "u1".into(),
                    published_at: 2,
                }],
                locks: Vec::new(),
                history: vec![BrandEvent {
                    id: "e1".into(),
                    company_id: company_id.into(),
                    record_id: "d1".into(),
                    action: "created".into(),
                    version: 1,
                    actor_id: "u1".into(),
                    reason: "seed".into(),
                    created_at: 3,
                }],
                active: None,
                initial: identity(),
                media: vec![BrandMedia {
                    id: "m1".into(),
                    name: None,
                }],
                actor_id: "u1".into(),
                can_manage,
                can_lock: false,
            }
        }
        let read = Access {
            ai_read: true,
            modules: vec!["brand".into()],
            ..Access::none()
        };
        let space = workspace("co1", false);
        let got = brand_record(&space, &read, "co1", "identity").expect("identity tab");
        assert_eq!(got.section, BrandRoute::Identity);
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.draft_ids, vec!["d1".to_owned()]);
        assert_eq!(got.version_ids, vec!["v1".to_owned()]);
        assert!(got.history_ids.is_empty());
        assert!(got.media_ids.is_empty());
        let got = brand_record(&space, &read, "co1", "history").expect("history tab");
        assert_eq!(got.section, BrandRoute::History);
        assert_eq!(got.history_ids, vec!["e1".to_owned()]);
        assert!(got.draft_ids.is_empty());
        assert_eq!(
            brand_record(&space, &Access::none(), "co1", "identity"),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            brand_record(
                &space,
                &Access {
                    ai_read: true,
                    ..Access::none()
                },
                "co1",
                "identity"
            ),
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            brand_record(&space, &read, "co2", "identity"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            brand_record(&space, &read, "co1", "overview"),
            Err(AdminError::NotFound)
        );
        assert_eq!(
            brand_record(&space, &read, "co1", "media"),
            Err(AdminError::Forbidden)
        );
        let managed = workspace("co1", true);
        let got = brand_record(&managed, &read, "co1", "media").expect("media tab");
        assert_eq!(got.media_ids, vec!["m1".to_owned()]);
        let owner = Access {
            ai_read: true,
            modules: vec!["brand".into()],
            role: Some("holding_owner".into()),
            ..Access::none()
        };
        assert!(brand_record(&space, &owner, "co1", "media").is_ok());
        let mut mixed = workspace("co1", false);
        mixed.drafts[0].company_id = "co2".into();
        assert_eq!(
            brand_record(&mixed, &read, "co1", "identity"),
            Err(AdminError::Unavailable(
                "company mismatch in brand identity workspace".into()
            ))
        );
        let empty = BrandWorkspace {
            drafts: Vec::new(),
            versions: Vec::new(),
            locks: Vec::new(),
            history: Vec::new(),
            active: None,
            initial: identity(),
            media: Vec::new(),
            actor_id: "u1".into(),
            can_manage: false,
            can_lock: false,
        };
        assert_eq!(
            brand_record(&empty, &read, "co1", "identity"),
            Err(AdminError::Unavailable(
                "company mismatch in brand identity workspace".into()
            ))
        );
    }
}

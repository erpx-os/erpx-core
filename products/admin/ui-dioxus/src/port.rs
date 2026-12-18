use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub ai_read: bool,
    pub iam_read: bool,
    pub ai_manage: bool,
    pub iam_manage: bool,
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

    pub fn is_holding_owner(&self) -> bool {
        self.role.as_deref() == Some("holding_owner")
    }

    pub fn can_invite(&self) -> bool {
        self.is_holding_owner()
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
    pub evaluated_at: i64,
    pub current_assignment_id: String,
    pub current_user_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamChange {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub const IAM_LIMIT: usize = 1000;
pub const IAM_REASON_LIMIT: usize = 1000;
pub const IAM_VERSION_LIMIT: i64 = 1_000_000_000;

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
        matches!(self, Self::BillingCost | Self::BillingStatement)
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
    BrandDraft(BrandDraft),
    BrandVersion(BrandVersion),
    BillingCost(BillingCost),
    BillingStatement(BillingInvoice),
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
            Self::BrandDraft(row) => &row.id,
            Self::BrandVersion(row) => &row.id,
            Self::BillingCost(row) => &row.id,
            Self::BillingStatement(row) => &row.id,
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
                Some(RecordDetail::Invocation(row)) => Ok(Some(row)),
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Agent evidence response".into(),
                )),
            }
        })
    }

    fn get_session<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Session>> {
        Box::pin(async move {
            match self.get_record(RecordKind::AgentSession, id).await? {
                None => Ok(None),
                Some(RecordDetail::Session(row)) => Ok(Some(row)),
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Agent evidence response".into(),
                )),
            }
        })
    }

    fn get_pool<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Pool>> {
        Box::pin(async move {
            match self.get_record(RecordKind::AgentPool, id).await? {
                None => Ok(None),
                Some(RecordDetail::Pool(row)) => Ok(Some(row)),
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
            match self.get_record(RecordKind::IamAssignment, id).await? {
                None => Ok(None),
                Some(RecordDetail::IamAssignment(row)) => Ok(Some(row)),
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in IAM assignment response".into(),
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
                Some(RecordDetail::BillingCost(row)) => Ok(Some(row)),
                Some(_) => Err(AdminError::Unavailable(
                    "record kind mismatch in Billing response".into(),
                )),
            }
        })
    }

    fn get_billing_statement<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BillingInvoice>> {
        Box::pin(async move {
            match self.get_record(RecordKind::BillingStatement, id).await? {
                None => Ok(None),
                Some(RecordDetail::BillingStatement(row)) => Ok(Some(row)),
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
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpAdminPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
    seen: Mutex<Option<Access>>,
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
            transport,
            seen: Mutex::new(None),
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
            self.capture_access(url, &reply.body);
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
        let agents_prefix = format!("{agents}/");
        let iam_prefix = format!("{iam}/");
        if !(url == agents
            || url.starts_with(&agents_prefix)
            || url == iam
            || url.starts_with(&iam_prefix))
        {
            return;
        }
        if let Some(access) = access_of_body(body) {
            if let Ok(mut slot) = self.seen.lock() {
                *slot = Some(access);
            }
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
        governance_of(&data, self.expected_company())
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
        iam_workspace_of(&data, self.expected_company())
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

    fn billing_workspace(&self) -> Result<BillingWorkspace, AdminError> {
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
        let can_manage = billing_context_manage(&root).ok_or_else(|| {
            AdminError::Unavailable("malformed billing workspace context".into())
        })?;
        billing_workspace_of(&data, can_manage)
    }

    fn post_command(&self, body: &Value, key: &str) -> Result<Value, AdminError> {
        self.post_to(&self.url(""), body, key, false)
    }

    fn post_to(
        &self,
        url: &str,
        body: &Value,
        key: &str,
        json_body: bool,
    ) -> Result<Value, AdminError> {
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
                    Ok(Some(RecordDetail::Invocation(parsed)))
                }
                RecordKind::AgentSession => {
                    let parsed = session_of(row)
                        .ok_or_else(|| AdminError::Unavailable("malformed session row".into()))?;
                    if parsed.id != id {
                        return Err(AdminError::Unavailable("session id mismatch".into()));
                    }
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
            workspace_of(&data, self.expected_company())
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
            let mut headers: Vec<(String, String)> = self
                .send_headers()
                .into_iter()
                .filter(|(name, _)| !name.eq_ignore_ascii_case("idempotency-key"))
                .collect();
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
            let body = serde_json::json!({
                "entity": "session",
                "id": id,
                "action": action.as_str(),
                "expectedVersion": expected_version,
                "reason": reason,
            })
            .to_string();
            let url = format!(
                "{}/api/v1/holdings/{}/agents",
                self.base,
                escape(&self.slug)
            );
            let reply = self
                .transport
                .post(&url, &headers, &body)
                .map_err(FetchError::Transport)
                .map_err(|error| error.into_error())?;
            if !(200..300).contains(&reply.status) {
                let status = reply.status;
                return Err(FetchError::Http {
                    status,
                    code: error_code(&reply.body),
                    message: error_message(&reply.body)
                        .unwrap_or_else(|| format!("http {status}")),
                }
                .into_error());
            }
            self.capture_access(&url, &reply.body);
            let data = data_of(&reply.body)?;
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
}

fn access_of_body(body: &str) -> Option<Access> {
    let root: Value = serde_json::from_str(body).ok()?;
    let context = root.get("context")?;
    let permissions = context.get("permissions")?.as_array()?;
    let has = |name: &str| permissions.iter().any(|item| item.as_str() == Some(name));
    Some(Access {
        ai_read: has("records.read"),
        iam_read: has("iam.read"),
        ai_manage: has("ai.manage"),
        iam_manage: has("iam.manage"),
        role: req_text(context, "role", 200).filter(|value| !value.is_empty()),
    })
}

fn billing_context_manage(root: &Value) -> Option<bool> {
    let context = root.get("context")?;
    let platform = context.get("platform")?.as_bool()?;
    let role = req_text(context, "role", 200).filter(|value| !value.is_empty())?;
    Some(platform && role == "platform_admin")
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
    let root: Value =
        serde_json::from_str(body).map_err(|error| AdminError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| AdminError::Unavailable("missing data envelope".into()))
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
    if raw_assignments.len() > IAM_LIMIT || raw_roles.len() > IAM_LIMIT {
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
        assignments
            .iter()
            .map(|row| row.company_id.as_str())
            .chain(role_companies.iter().map(|company| company.as_str())),
        "company mismatch in iam assignment workspace",
    )?;
    Ok(IamWorkspace {
        assignments,
        roles,
        evaluated_at,
        current_assignment_id: req_text(data, "currentAssignmentId", 200)
            .ok_or_else(malformed)?,
        current_user_id: req_text(data, "currentUserId", 200).ok_or_else(malformed)?,
        scope_kind,
        scope_node_id: opt_text(data, "scopeNodeId", 200).ok_or_else(malformed)?,
    })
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

fn billing_multiline_text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && !value.chars().any(|character| {
            character.is_control() && !matches!(character, '\n' | '\r' | '\t')
        })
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
    let note = req_text(row, "note", 2000)?;
    if !billing_multiline_text(&note, 2000) {
        return None;
    }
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

fn billing_audit_of(row: &Value) -> Option<BillingAudit> {
    let reason = req_text(row, "reason", BILLING_REASON_LIMIT)?;
    if !billing_multiline_text(&reason, BILLING_REASON_LIMIT) {
        return None;
    }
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

fn billing_workspace_of(data: &Value, can_manage: bool) -> Result<BillingWorkspace, AdminError> {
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

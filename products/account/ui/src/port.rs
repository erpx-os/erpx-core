use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{data_envelope, error_message, escape, public_headers};
use erpx_client::{Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub email: String,
    pub language: String,
    pub appearance: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileSave {
    pub account_key: String,
    pub name: String,
    pub expected_name: String,
    pub language: String,
    pub appearance: String,
    pub expected_version: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Family {
    pub handle: String,
    pub current: bool,
    pub created_at: i64,
    pub expires_at: i64,
    pub user_agent: Option<String>,
    pub audiences: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Security {
    pub account_key: String,
    pub revision: String,
    pub mfa_enabled: bool,
    pub mfa_fresh_until: Option<i64>,
    pub families: Vec<Family>,
    pub legacy_sessions: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invitation {
    pub name: String,
    pub email: String,
    pub existing_account: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitationListItem {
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
pub struct InvitationListScope {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnboardingView {
    pub enabled: bool,
    pub slot: Option<OnboardingSlot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnboardingSlot {
    pub state: String,
    pub slug: String,
    pub company_name: String,
    pub branch_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnboardingInput {
    pub company_name: String,
    pub branch_name: String,
    pub slug: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkContextQuery {
    pub from: String,
    pub company_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkContextUser {
    pub id: String,
    pub name: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkCurrent {
    Platform,
    Holding {
        holding_slug: String,
        company_id: String,
    },
    Branch {
        holding_slug: String,
        company_id: String,
        branch_id: String,
    },
    Department {
        holding_slug: String,
        company_id: String,
        branch_id: Option<String>,
        department_id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkProblem {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkContextRef {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkAssignment {
    pub id: String,
    pub role: String,
    pub scope_kind: String,
    pub company_id: Option<String>,
    pub scope_node_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkChoiceDepartment {
    pub id: String,
    pub label: String,
    pub destination: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkChoiceBranch {
    pub id: String,
    pub label: String,
    pub destination: Option<String>,
    pub departments: Vec<WorkChoiceDepartment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkChoiceCompany {
    pub id: String,
    pub label: String,
    pub destination: Option<String>,
    pub branches: Vec<WorkChoiceBranch>,
    pub departments: Vec<WorkChoiceDepartment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkChoice {
    Platform {
        label: String,
        destination: String,
    },
    Holding {
        holding_slug: String,
        label: String,
        companies: Vec<WorkChoiceCompany>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkContext {
    pub user: WorkContextUser,
    pub from: String,
    pub status: String,
    pub same_workspace: bool,
    pub can_use_workspace: bool,
    pub requires_workspace_selection: bool,
    pub current: Option<WorkCurrent>,
    pub can_manage_erpx: bool,
    pub assignments: Vec<WorkAssignment>,
    pub assignment_id: Option<String>,
    pub revision: i64,
    pub context: Option<WorkContextRef>,
    pub problem: Option<WorkProblem>,
    pub choices: Vec<WorkChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub permission: String,
    pub result: String,
    pub reasons: Vec<String>,
    pub conditions: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevokeScope {
    Family,
    All,
}

impl RevokeScope {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Family => "family",
            Self::All => "all",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevokeInput {
    pub account_key: String,
    pub expected_revision: String,
    pub scope: RevokeScope,
    pub family: Option<String>,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revoked {
    pub revoked: bool,
    pub count: i64,
    pub reauthenticate: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    pub id: String,
    pub company: String,
    pub role: String,
    pub scope: String,
    pub expires_at: i64,
    pub active: bool,
    pub identity: String,
    pub decisions: Vec<Decision>,
    pub holding_id: Option<String>,
    pub company_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessReviewCampaign {
    pub id: String,
    pub name: String,
    pub due_at: i64,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessReviewItem {
    pub id: String,
    pub campaign_id: String,
    pub user_id: String,
    pub user_name: Option<String>,
    pub role: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub source: String,
    pub valid_until: i64,
    pub decision: String,
    pub decision_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessReviews {
    pub campaigns: Vec<AccessReviewCampaign>,
    pub items: Vec<AccessReviewItem>,
    pub current_user_id: String,
    pub person_user_ids: Vec<String>,
    pub evaluated_at: i64,
    pub scope_kind: String,
    pub can_review: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessReviewStartInput {
    pub name: String,
    pub due_at: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessReviewDecisionInput {
    pub item_id: String,
    pub expected_campaign_version: i64,
    pub decision: String,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessReviewCancelInput {
    pub campaign_id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessReviewReceipt {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitcherUser {
    pub id: String,
    pub name: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitcherWorkspace {
    pub key: String,
    pub label: String,
    pub kind: String,
    pub holding: String,
    pub company: String,
    pub workspace: String,
    pub branch: Option<String>,
    pub product_id: String,
    pub company_id: String,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleVersion {
    Number(i64),
    Text(String),
}

impl RoleVersion {
    pub fn wire(&self) -> Value {
        match self {
            Self::Number(number) => Value::Number((*number).into()),
            Self::Text(text) => Value::String(text.clone()),
        }
    }

    pub fn line(&self) -> String {
        match self {
            Self::Number(number) => number.to_string(),
            Self::Text(text) => text.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitcherRole {
    pub id: String,
    pub label: String,
    pub version: RoleVersion,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderChoice {
    pub id: String,
    pub label: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderContext {
    pub account_key: String,
    pub context_key: String,
    pub selected_id: String,
    pub revision: i64,
    pub choices: Vec<ProviderChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitcherContext {
    pub user: SwitcherUser,
    pub workspaces: Vec<SwitcherWorkspace>,
    pub workspace: Option<SwitcherWorkspace>,
    pub roles: Vec<SwitcherRole>,
    pub revision: i64,
    pub provider: Option<ProviderContext>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleSelection {
    pub workspace_key: String,
    pub assignment_id: String,
    pub revision: i64,
    pub version: RoleVersion,
    pub account_key: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleSelected {
    pub href: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickArea {
    MyAccess,
    Security,
    WorkRole,
}

impl QuickArea {
    pub fn wire(self) -> &'static str {
        match self {
            Self::MyAccess => "my-access",
            Self::Security => "security",
            Self::WorkRole => "work-role",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickAccess {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickSave {
    pub area: QuickArea,
    pub from: Option<String>,
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimePreference {
    pub mode: String,
    pub time_zone: Option<String>,
    pub hour_cycle: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimePreferenceSave {
    pub user_id: String,
    pub mode: String,
    pub time_zone: Option<String>,
    pub hour_cycle: String,
    pub expected_version: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstAdminInput {
    pub name: String,
    pub email: String,
    pub password: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedFirstAdmin {
    pub user_id: String,
    pub assignment_id: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MfaEnrollInput {
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MfaVerifyInput {
    pub code: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInitializeInput {
    pub revision: Option<i64>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MfaEnrollment {
    pub secret: String,
    pub uri: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MfaVerified {
    pub verified_until: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmergencyAccessRow {
    pub company_id: String,
    pub holding_slug: Option<String>,
    pub scope_label: String,
    pub reason: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmergencyStatus {
    pub access: Vec<EmergencyAccessRow>,
    pub unavailable_scopes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmergencyInput {
    pub holding_slug: Option<String>,
    pub company_id: String,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmergencyActivated {
    pub expires_at: i64,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmergencyRevoked {
    pub revoked: bool,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceAccount {
    pub handle: String,
    pub name: String,
    pub email: String,
    pub image: Option<String>,
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceAccounts {
    pub initialized: bool,
    pub revision: i64,
    pub maximum: i64,
    pub accounts: Vec<DeviceAccount>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceSelection {
    pub handle: String,
    pub revision: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedSession {
    pub id: String,
    pub user_id: String,
    pub expires_at: String,
    pub created_at: String,
    pub updated_at: String,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRevoke {
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionReceipt {
    pub status: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileImageUpdate {
    pub image: Option<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub user_id: String,
    pub name: String,
    pub email: String,
    pub email_verified: bool,
    pub image: Option<String>,
    pub session_id: String,
    pub expires_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedUser {
    pub id: String,
    pub name: String,
    pub email: String,
    pub email_verified: bool,
    pub image: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInInput {
    pub email: String,
    pub password: String,
    pub revision: Option<i64>,
    pub callback_url: Option<String>,
    pub remember_me: Option<bool>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectorySignInInput {
    pub connection_id: String,
    pub username: String,
    pub password: String,
    pub revision: Option<i64>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryReceipt {
    pub success: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyEmailTokenInput {
    pub token: String,
    pub callback_url: Option<String>,
    pub revision: Option<i64>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasswordResetRequest {
    pub email: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasswordResetInput {
    pub token: String,
    pub new_password: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerificationRequestInput {
    pub email: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinInput {
    pub holding: String,
    pub token: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignUpInput {
    pub name: String,
    pub email: String,
    pub password: String,
    pub invitation_token: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasswordChangeInput {
    pub current_password: String,
    pub new_password: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyPasswordInput {
    pub password: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryGrantInput {
    pub person_id: String,
    pub role: String,
    pub scope: String,
    pub expires_at: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryRevokeInput {
    pub person_id: String,
    pub assignment_id: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitationActionInput {
    pub person_id: String,
    pub invitation_id: String,
    pub retry: bool,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanyRevokeInput {
    pub user_id: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessReceipt {
    pub message: Option<String>,
    pub token: Option<String>,
    pub id: Option<String>,
}

pub const BUSINESS_ROLES: [&str; 36] = [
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
pub enum AccountError {
    Unauthorized,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for AccountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AccountError::Unauthorized => write!(f, "unauthorized"),
            AccountError::NotFound => write!(f, "not found"),
            AccountError::Conflict(message) => write!(f, "conflict: {message}"),
            AccountError::Unavailable(message) => write!(f, "unavailable: {message}"),
            AccountError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for AccountError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, AccountError>> + Send + 'a>>;

pub trait AccountPort: Send + Sync {
    fn get_profile<'a>(&'a self) -> Fut<'a, Profile>;

    fn save_profile<'a>(&'a self, input: &'a ProfileSave) -> Fut<'a, Profile>;

    fn get_security<'a>(&'a self) -> Fut<'a, Security>;

    fn get_onboarding<'a>(&'a self) -> Fut<'a, OnboardingView> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account onboarding read is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn submit_onboarding<'a>(&'a self, _input: &'a OnboardingInput) -> Fut<'a, Option<String>> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account onboarding submission is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn inspect_invitation<'a>(&'a self, token: &'a str) -> Fut<'a, Invitation>;

    fn accept_invitation<'a>(
        &'a self,
        _token: &'a str,
        _password: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account invitation activation is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn enroll_legal_invitation<'a>(
        &'a self,
        _token: &'a str,
        _name: &'a str,
        _password: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Legal invitation enrollment is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn revoke_security<'a>(&'a self, _input: &'a RevokeInput) -> Fut<'a, Revoked> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account security revoke is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn enroll_mfa<'a>(&'a self, _input: &'a MfaEnrollInput) -> Fut<'a, MfaEnrollment> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account authenticator enrollment is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn verify_mfa<'a>(&'a self, _input: &'a MfaVerifyInput) -> Fut<'a, MfaVerified> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account authenticator verification is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn get_emergency<'a>(&'a self) -> Fut<'a, EmergencyStatus> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account temporary access read is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn activate_emergency<'a>(&'a self, _input: &'a EmergencyInput) -> Fut<'a, EmergencyActivated> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account temporary access activation is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn revoke_emergency<'a>(&'a self, _input: &'a EmergencyInput) -> Fut<'a, EmergencyRevoked> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account temporary access revocation is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn list_device_accounts<'a>(&'a self) -> Fut<'a, DeviceAccounts> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account saved accounts read is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn initialize_device_accounts<'a>(
        &'a self,
        _input: &'a DeviceInitializeInput,
    ) -> Fut<'a, DeviceAccounts> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account saved accounts setup is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn set_active_device<'a>(&'a self, _input: &'a DeviceSelection) -> Fut<'a, DeviceAccounts> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account saved account selection is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn sign_in_device_account<'a>(
        &'a self,
        _input: &'a SignInInput,
    ) -> Fut<'a, DeviceAccounts> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account device sign-in is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn list_sessions<'a>(&'a self) -> Fut<'a, Vec<ListedSession>> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account sign-in list is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn revoke_other_sessions<'a>(&'a self, _input: &'a SessionRevoke) -> Fut<'a, SessionReceipt> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account sign-in revocation is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn revoke_all_sessions<'a>(&'a self, _input: &'a SessionRevoke) -> Fut<'a, SessionReceipt> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account sign-in revocation is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account current sign-in read is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn sign_out<'a>(&'a self, _input: &'a SessionRevoke) -> Fut<'a, SessionReceipt> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account sign-out is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn update_profile_image<'a>(
        &'a self,
        _input: &'a ProfileImageUpdate,
    ) -> Fut<'a, SessionReceipt> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account profile image update is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn sign_in_email<'a>(&'a self, _input: &'a SignInInput) -> Fut<'a, SignedUser> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account email sign-in is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn sign_in_directory<'a>(
        &'a self,
        _input: &'a DirectorySignInInput,
    ) -> Fut<'a, DirectoryReceipt> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account directory sign-in is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn verify_email_token<'a>(&'a self, _input: &'a VerifyEmailTokenInput) -> Fut<'a, SignedUser> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account email verification is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn request_password_reset<'a>(&'a self, _input: &'a PasswordResetRequest) -> Fut<'a, ()> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account password reset request is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn reset_password<'a>(&'a self, _input: &'a PasswordResetInput) -> Fut<'a, ()> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account password reset is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn request_verification<'a>(&'a self, _input: &'a VerificationRequestInput) -> Fut<'a, ()> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account verification email request is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn join_company<'a>(&'a self, _input: &'a JoinInput) -> Fut<'a, ()> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account company join is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn sign_up<'a>(&'a self, _input: &'a SignUpInput) -> Fut<'a, ()> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account sign-up is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn change_password<'a>(&'a self, _input: &'a PasswordChangeInput) -> Fut<'a, ()> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account password change is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn verify_password<'a>(&'a self, _input: &'a VerifyPasswordInput) -> Fut<'a, SessionReceipt> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account password confirmation is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, Vec<Assignment>> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account access read is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn get_assignment<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Assignment>> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account access detail read is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn list_invitations<'a>(
        &'a self,
        _scope: &'a InvitationListScope,
    ) -> Fut<'a, Vec<InvitationListItem>> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account activation invitations read is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn list_access_reviews<'a>(&'a self) -> Fut<'a, AccessReviews> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Access reviews are unavailable in this port.".to_owned(),
            ))
        })
    }

    fn start_access_review<'a>(
        &'a self,
        _input: &'a AccessReviewStartInput,
    ) -> Fut<'a, AccessReviewReceipt> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Access reviews are unavailable in this port.".to_owned(),
            ))
        })
    }

    fn decide_access_review_item<'a>(
        &'a self,
        _input: &'a AccessReviewDecisionInput,
    ) -> Fut<'a, AccessReviewReceipt> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Access reviews are unavailable in this port.".to_owned(),
            ))
        })
    }

    fn cancel_access_review<'a>(
        &'a self,
        _input: &'a AccessReviewCancelInput,
    ) -> Fut<'a, AccessReviewReceipt> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Access reviews are unavailable in this port.".to_owned(),
            ))
        })
    }

    fn grant_directory_access<'a>(
        &'a self,
        _input: &'a DirectoryGrantInput,
        _invite: bool,
    ) -> Fut<'a, AccessReceipt> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account access grant is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn revoke_directory_assignment<'a>(
        &'a self,
        _input: &'a DirectoryRevokeInput,
    ) -> Fut<'a, AccessReceipt> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account access revocation is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn invitation_action<'a>(
        &'a self,
        _input: &'a InvitationActionInput,
    ) -> Fut<'a, AccessReceipt> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account invitation action is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn revoke_company_access<'a>(
        &'a self,
        _input: &'a CompanyRevokeInput,
    ) -> Fut<'a, AccessReceipt> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account company access revocation is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn get_work_context<'a>(&'a self, _query: &'a WorkContextQuery) -> Fut<'a, WorkContext> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account work context read is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn get_switcher_context<'a>(&'a self, _workspace: Option<&'a str>) -> Fut<'a, SwitcherContext> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account role context read is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn select_role<'a>(&'a self, _input: &'a RoleSelection) -> Fut<'a, RoleSelected> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account role selection is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn get_quick_access<'a>(
        &'a self,
        _area: QuickArea,
        _from: Option<&'a str>,
    ) -> Fut<'a, QuickAccess> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account quick access read is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn save_quick_access<'a>(&'a self, _input: &'a QuickSave) -> Fut<'a, QuickAccess> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account quick access save is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn get_time_preference<'a>(&'a self, _user_id: &'a str) -> Fut<'a, TimePreference> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account time settings read is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn save_time_preference<'a>(
        &'a self,
        _input: &'a TimePreferenceSave,
    ) -> Fut<'a, TimePreference> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account time settings save is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn create_first_administrator<'a>(
        &'a self,
        _input: &'a FirstAdminInput,
    ) -> Fut<'a, CreatedFirstAdmin> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "First administrator bootstrap runs from the operator CLI (erpx-server first-admin); no browser command exists."
                    .to_owned(),
            ))
        })
    }
}

const CTX_HEADERS: [&str; 17] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-user",
    "x-erpx-context-holding",
    "x-erpx-context-branch",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-requested-company",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-context-department",
    "x-erpx-context-permissions",
];

pub struct HttpAccountPort<T: Transport> {
    base: String,
    headers: Vec<(String, String)>,
    transport: T,
    holding: Option<String>,
}

impl<T: Transport> HttpAccountPort<T> {
    pub fn new(base_url: impl Into<String>, headers: Vec<(String, String)>, transport: T) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            headers,
            transport,
            holding: None,
        }
    }

    pub fn with_holding(
        base_url: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
        holding_slug: impl Into<String>,
    ) -> Self {
        Self {
            holding: Some(holding_slug.into()),
            ..Self::new(base_url, headers, transport)
        }
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut blocked = CTX_HEADERS.to_vec();
        blocked.extend(["idempotency-key", "content-type"]);
        public_headers(&self.headers, &blocked)
            .into_iter()
            .filter(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-"))
            .collect()
    }

    fn url(&self, suffix: &str) -> String {
        format!("{}{suffix}", self.base)
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        self.get_with(suffix, &[])
    }

    fn get_with(
        &self,
        suffix: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, FetchError> {
        let mut headers = self.send_headers();
        headers.extend(extra.iter().cloned());
        let reply = self
            .transport
            .get(&self.url(suffix), &headers)
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, AccountError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn post(
        &self,
        suffix: &str,
        extra: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, AccountError> {
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.extend(extra.iter().cloned());
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }

    fn patch(
        &self,
        suffix: &str,
        extra: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, AccountError> {
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.extend(extra.iter().cloned());
        let reply = self
            .transport
            .patch(&self.url(suffix), &headers, body)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }

    fn fetch_profile(&self) -> Result<Profile, AccountError> {
        let reply = self.get("/api/v1/account/profile")?;
        let data = data_of(&reply.body)?;
        profile_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed profile in Account response".into())
        })
    }

    fn fetch_save_profile(&self, input: &ProfileSave) -> Result<Profile, AccountError> {
        let name = checked_profile_save(input)?;
        let body = serde_json::json!({
            "accountKey": input.account_key,
            "name": name,
            "expectedName": input.expected_name,
            "language": input.language,
            "appearance": input.appearance,
            "expectedVersion": input.expected_version,
        });
        let reply = self.patch(
            "/api/v1/account/profile",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        let data = data_of(&reply.body)?;
        let saved = profile_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed profile in Account response".into())
        })?;
        if saved.name != name
            || saved.language != input.language
            || saved.appearance != input.appearance
            || saved.version != input.expected_version + 1
        {
            return Err(AccountError::Unavailable(
                "Saved account settings could not be confirmed. Reload and review the current settings before trying again.".into(),
            ));
        }
        Ok(saved)
    }

    fn fetch_security(&self) -> Result<Security, AccountError> {
        let reply = self.get("/api/v1/account/security")?;
        let data = data_of(&reply.body)?;
        security_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed security in Account response".into())
        })
    }

    fn fetch_onboarding(&self) -> Result<OnboardingView, AccountError> {
        let reply = self.get("/api/v1/onboarding")?;
        let data = data_of(&reply.body)?;
        onboarding_view_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed onboarding in Account response".into())
        })
    }

    fn fetch_submit_onboarding(
        &self,
        input: &OnboardingInput,
    ) -> Result<Option<String>, AccountError> {
        let (company_name, branch_name) = checked_onboarding(input)?;
        let body = serde_json::json!({
            "companyName": company_name,
            "branchName": branch_name,
            "slug": input.slug,
        });
        let mut extra = Vec::new();
        if !self
            .send_headers()
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("origin"))
        {
            if let Some(origin) = origin_of(&self.base) {
                extra.push(("origin".to_owned(), origin));
            }
        }
        let reply = self.post("/api/v1/onboarding", &extra, &body.to_string())?;
        let data = data_of(&reply.body)?;
        onboarding_href_of(&data, &input.slug).ok_or_else(|| {
            AccountError::Unavailable("malformed onboarding in Account response".into())
        })
    }

    fn fetch_accept(
        &self,
        token: &str,
        password: &str,
        key: &str,
    ) -> Result<(), AccountError> {
        checked_token(token)?;
        if password.is_empty() || password.chars().count() > 128 {
            return Err(AccountError::Invalid(
                "Use a password of 1 to 128 characters.".into(),
            ));
        }
        checked_key(key)?;
        let body = serde_json::json!({ "token": token, "password": password }).to_string();
        let reply = self.post("/api/v1/account-invitations", &self.cmd_extra(key), &body)?;
        let data = data_of(&reply.body)?;
        if !exact_keys(&data, &["activated"]) || data.get("activated") != Some(&Value::Bool(true)) {
            return Err(AccountError::Unavailable(
                "malformed activation in Account response".into(),
            ));
        }
        Ok(())
    }

    fn fetch_enroll_legal(
        &self,
        token: &str,
        name: &str,
        password: &str,
        key: &str,
    ) -> Result<(), AccountError> {
        let name = name.trim();
        if token.is_empty() || token.encode_utf16().count() > 8000 {
            return Err(AccountError::Invalid(
                "Open the complete invitation link from your email.".into(),
            ));
        }
        if name.is_empty() || name.encode_utf16().count() > 100 {
            return Err(AccountError::Invalid("Enter your name.".into()));
        }
        if !(12..=200).contains(&password.encode_utf16().count()) {
            return Err(AccountError::Invalid(
                "Use a password of 12 to 200 characters.".into(),
            ));
        }
        checked_key(key)?;
        let body = serde_json::json!({ "token": token, "name": name, "password": password })
            .to_string();
        let reply = self.post("/api/legal-portal/enroll", &self.cmd_extra(key), &body)?;
        let data = data_of(&reply.body)?;
        if !exact_keys(&data, &["enrolled"]) || data.get("enrolled") != Some(&Value::Bool(true)) {
            return Err(AccountError::Unavailable(
                "malformed enrollment in Legal response".into(),
            ));
        }
        Ok(())
    }

    fn fetch_revoke(&self, input: &RevokeInput) -> Result<Revoked, AccountError> {
        let reason = checked_revoke(input)?;
        let mut body = serde_json::json!({
            "accountKey": input.account_key,
            "expectedRevision": input.expected_revision,
            "scope": input.scope.wire(),
            "reason": reason,
        });
        if let Some(family) = &input.family {
            body["family"] = Value::String(family.clone());
        }
        let extra = vec![("idempotency-key".to_owned(), input.key.clone())];
        let reply = self.post("/api/v1/account/security", &extra, &body.to_string())?;
        let data = data_of(&reply.body)?;
        revoked_of(&data)
            .ok_or_else(|| AccountError::Unavailable("malformed revoke in Account response".into()))
    }

    fn fetch_enroll_mfa(&self, input: &MfaEnrollInput) -> Result<MfaEnrollment, AccountError> {
        checked_key(&input.key)?;
        let reply = self.post(
            "/api/v1/account/iam/mfa/enroll",
            &self.cmd_extra(&input.key),
            "{}",
        )?;
        let data = data_of(&reply.body)?;
        enrollment_of(&data).ok_or_else(|| {
            AccountError::Unavailable(
                "malformed authenticator enrollment in Account response".into(),
            )
        })
    }

    fn fetch_verify_mfa(&self, input: &MfaVerifyInput) -> Result<MfaVerified, AccountError> {
        if !valid_code(&input.code) {
            return Err(AccountError::Invalid(
                "Enter a six-digit authenticator code.".into(),
            ));
        }
        checked_key(&input.key)?;
        let body = serde_json::json!({ "code": input.code }).to_string();
        let reply = self.post(
            "/api/v1/account/iam/mfa/verify",
            &self.cmd_extra(&input.key),
            &body,
        )?;
        let data = data_of(&reply.body)?;
        verified_of(&data).ok_or_else(|| {
            AccountError::Unavailable(
                "malformed authenticator verification in Account response".into(),
            )
        })
    }

    fn fetch_emergency(&self) -> Result<EmergencyStatus, AccountError> {
        let reply = self.get("/api/v1/account/iam/emergency/active")?;
        let data = data_of(&reply.body)?;
        emergency_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed temporary access in Account response".into())
        })
    }

    fn fetch_activate_emergency(
        &self,
        input: &EmergencyInput,
    ) -> Result<EmergencyActivated, AccountError> {
        let reason = checked_emergency(input)?;
        let reply = self.post(
            "/api/v1/account/iam/emergency/activate",
            &emergency_extra(input),
            &emergency_body(input, &reason),
        )?;
        let data = data_of(&reply.body)?;
        activated_of(&data).ok_or_else(|| {
            AccountError::Unavailable(
                "malformed temporary access activation in Account response".into(),
            )
        })
    }

    fn fetch_revoke_emergency(
        &self,
        input: &EmergencyInput,
    ) -> Result<EmergencyRevoked, AccountError> {
        let reason = checked_emergency(input)?;
        let reply = self.post(
            "/api/v1/account/iam/emergency/revoke",
            &emergency_extra(input),
            &emergency_body(input, &reason),
        )?;
        let data = data_of(&reply.body)?;
        emergency_revoked_of(&data).ok_or_else(|| {
            AccountError::Unavailable(
                "malformed temporary access revocation in Account response".into(),
            )
        })
    }

    fn fetch_list_devices(&self) -> Result<DeviceAccounts, AccountError> {
        let reply = self.get("/api/v1/account/device-accounts")?;
        let data = data_of(&reply.body)?;
        devices_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed saved accounts in Account response".into())
        })
    }

    fn fetch_initialize_devices(
        &self,
        input: &DeviceInitializeInput,
    ) -> Result<DeviceAccounts, AccountError> {
        if input
            .revision
            .is_some_and(|value| !valid_device_revision(value))
        {
            return Err(AccountError::Invalid(
                "Review your current saved accounts.".into(),
            ));
        }
        checked_key(&input.key)?;
        let body = match input.revision {
            Some(value) => serde_json::json!({ "revision": value }).to_string(),
            None => "{}".to_owned(),
        };
        let reply = self.post(
            "/api/v1/account/device-accounts/initialize",
            &self.cmd_extra(&input.key),
            &body,
        )?;
        let data = data_of(&reply.body)?;
        devices_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed saved accounts in Account response".into())
        })
    }

    fn fetch_set_active_device(
        &self,
        input: &DeviceSelection,
    ) -> Result<DeviceAccounts, AccountError> {
        if !valid_device_handle(&input.handle) || !valid_device_revision(input.revision) {
            return Err(AccountError::Invalid(
                "Review your current saved accounts.".into(),
            ));
        }
        checked_key(&input.key)?;
        let body = serde_json::json!({
            "handle": input.handle,
            "revision": input.revision,
        });
        let reply = self.post(
            "/api/v1/account/device-accounts/active",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        let data = data_of(&reply.body)?;
        devices_of(&data).ok_or_else(|| {
            AccountError::Unavailable(
                "malformed saved account selection in Account response".into(),
            )
        })
    }

    fn fetch_list_sessions(&self) -> Result<Vec<ListedSession>, AccountError> {
        let reply = self.get("/api/auth/list-sessions")?;
        let root = root_of(&reply.body)?;
        sessions_of(&root).ok_or_else(|| {
            AccountError::Unavailable("malformed sign-ins in Account response".into())
        })
    }

    fn fetch_revoke_sessions(
        &self,
        input: &SessionRevoke,
        all: bool,
    ) -> Result<SessionReceipt, AccountError> {
        checked_session_revoke(input)?;
        let mut extra = vec![("idempotency-key".to_owned(), input.key.clone())];
        if !self
            .send_headers()
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("origin"))
        {
            if let Some(origin) = origin_of(&self.base) {
                extra.push(("origin".to_owned(), origin));
            }
        }
        let suffix = if all {
            "/api/auth/revoke-sessions"
        } else {
            "/api/auth/revoke-other-sessions"
        };
        let reply = self.post(suffix, &extra, "{}")?;
        let root = root_of(&reply.body)?;
        session_receipt_of(&root).ok_or_else(|| {
            AccountError::Unavailable("malformed sign-in revocation in Account response".into())
        })
    }

    fn fetch_current_session(&self) -> Result<Option<SessionInfo>, AccountError> {
        let reply = self.get("/api/auth/get-session")?;
        let root = root_of(&reply.body)?;
        if root.is_null() {
            return Ok(None);
        }
        current_session_of(&root).map(Some).ok_or_else(|| {
            AccountError::Unavailable("malformed current sign-in in Account response".into())
        })
    }

    fn fetch_sign_out(&self, input: &SessionRevoke) -> Result<SessionReceipt, AccountError> {
        checked_session_revoke(input)?;
        let reply = self.post("/api/auth/sign-out", &self.cmd_extra(&input.key), "{}")?;
        let root = root_of(&reply.body)?;
        session_receipt_of(&root).ok_or_else(|| {
            AccountError::Unavailable("malformed sign-out in Account response".into())
        })
    }

    fn fetch_update_profile_image(
        &self,
        input: &ProfileImageUpdate,
    ) -> Result<SessionReceipt, AccountError> {
        checked_profile_image(input)?;
        let body = serde_json::json!({ "image": input.image }).to_string();
        let reply = self.post(
            "/api/auth/update-user",
            &self.cmd_extra(&input.key),
            &body,
        )?;
        let root = root_of(&reply.body)?;
        session_receipt_of(&root).ok_or_else(|| {
            AccountError::Unavailable("malformed profile image in Account response".into())
        })
    }

    fn fetch_sign_in_email(&self, input: &SignInInput) -> Result<SignedUser, AccountError> {
        let body = checked_sign_in_body(input)?;
        let reply = self.post(
            "/api/auth/sign-in/email",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        let root = root_of(&reply.body)?;
        signed_user_of(&root)
            .ok_or_else(|| AccountError::Unavailable("malformed sign-in in Account response".into()))
    }

    fn fetch_sign_in_directory(
        &self,
        input: &DirectorySignInInput,
    ) -> Result<DirectoryReceipt, AccountError> {
        checked_directory_sign_in(input)?;
        let mut body = serde_json::json!({
            "connectionId": input.connection_id,
            "username": input.username,
            "password": input.password,
        });
        if let Some(revision) = input.revision {
            body["revision"] = Value::Number(revision.into());
        }
        let reply = self.post(
            "/api/auth/directory/sign-in",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        let root = root_of(&reply.body)?;
        directory_receipt_of(&root).ok_or_else(|| {
            AccountError::Unavailable(
                "malformed directory sign-in in Account response".into(),
            )
        })
    }

    fn fetch_sign_in_device(&self, input: &SignInInput) -> Result<DeviceAccounts, AccountError> {
        let body = checked_sign_in_body(input)?;
        let reply = self.post(
            "/api/v1/account/device-accounts/sign-in",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        let data = data_of(&reply.body)?;
        devices_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed saved accounts in Account response".into())
        })
    }

    fn fetch_verify_email_token(
        &self,
        input: &VerifyEmailTokenInput,
    ) -> Result<SignedUser, AccountError> {
        if !opaque_handle(&input.token) {
            return Err(AccountError::Invalid(
                "This link expired, was replaced or was already used. Request a new link.".into(),
            ));
        }
        if input
            .revision
            .is_some_and(|value| !valid_device_revision(value))
        {
            return Err(AccountError::Invalid(
                "Review your current saved accounts.".into(),
            ));
        }
        if let Some(callback_url) = &input.callback_url {
            checked_return_path(callback_url)?;
        }
        checked_key(&input.key)?;
        let mut body = serde_json::json!({ "token": input.token });
        if let Some(callback_url) = &input.callback_url {
            body["callbackURL"] = Value::String(callback_url.clone());
        }
        if let Some(revision) = input.revision {
            body["revision"] = Value::Number(revision.into());
        }
        let reply = self.post(
            "/api/auth/verify-email",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        let root = root_of(&reply.body)?;
        signed_user_of(&root)
            .filter(|user| user.email_verified)
            .ok_or_else(|| {
                AccountError::Unavailable(
                    "malformed email verification in Account response".into(),
                )
            })
    }

    fn cmd_extra(&self, key: &str) -> Vec<(String, String)> {
        let mut extra = vec![("idempotency-key".to_owned(), key.to_owned())];
        if !self
            .send_headers()
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("origin"))
        {
            if let Some(origin) = origin_of(&self.base) {
                extra.push(("origin".to_owned(), origin));
            }
        }
        extra
    }

    fn fetch_request_reset(&self, input: &PasswordResetRequest) -> Result<(), AccountError> {
        let email = checked_email(&input.email)?;
        checked_key(&input.key)?;
        let body = serde_json::json!({ "email": email, "redirectTo": "/reset-password" });
        let reply = self.post(
            "/api/auth/request-password-reset",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        operation_of(&root_of(&reply.body)?)
            .ok_or_else(|| AccountError::Unavailable("malformed reset request".into()))
    }

    fn fetch_reset_password(&self, input: &PasswordResetInput) -> Result<(), AccountError> {
        if !opaque_handle(&input.token) {
            return Err(AccountError::Invalid(
                "This link expired, was replaced or was already used. Request a new link.".into(),
            ));
        }
        checked_credential_password(&input.new_password)?;
        checked_key(&input.key)?;
        let body = serde_json::json!({ "newPassword": input.new_password, "token": input.token });
        let reply = self.post(
            "/api/auth/reset-password",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        operation_of(&root_of(&reply.body)?)
            .ok_or_else(|| AccountError::Unavailable("malformed password reset".into()))
    }

    fn fetch_request_verification(
        &self,
        input: &VerificationRequestInput,
    ) -> Result<(), AccountError> {
        let email = checked_email(&input.email)?;
        checked_key(&input.key)?;
        let body = serde_json::json!({ "email": email, "callbackURL": "/onboarding" });
        let reply = self.post(
            "/api/auth/send-verification-email",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        operation_of(&root_of(&reply.body)?)
            .ok_or_else(|| AccountError::Unavailable("malformed verification request".into()))
    }

    fn fetch_join(&self, input: &JoinInput) -> Result<(), AccountError> {
        checked_join(input)?;
        let body = serde_json::json!({ "holding": input.holding, "token": input.token });
        let reply = self.post(
            "/api/v1/join",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        let data = data_of(&reply.body)?;
        if exact_keys(&data, &["joined"]) && data.get("joined") == Some(&Value::Bool(true)) {
            Ok(())
        } else {
            Err(AccountError::Unavailable(
                "malformed join in Account response".into(),
            ))
        }
    }

    fn fetch_sign_up(&self, input: &SignUpInput) -> Result<(), AccountError> {
        let name = checked_signup_name(&input.name)?;
        let email = checked_email(&input.email)?;
        checked_credential_password(&input.password)?;
        if !opaque_handle(&input.invitation_token) {
            return Err(AccountError::Invalid(
                "Enter the invitation code from your invitation email.".into(),
            ));
        }
        checked_key(&input.key)?;
        let body = serde_json::json!({
            "name": name,
            "email": email,
            "password": input.password,
            "callbackURL": "/onboarding",
            "invitationToken": input.invitation_token,
        });
        let reply = self.post(
            "/api/auth/sign-up/email",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        operation_of(&root_of(&reply.body)?).ok_or_else(|| {
            AccountError::Unavailable("malformed sign-up in Account response".into())
        })
    }

    fn fetch_change_password(&self, input: &PasswordChangeInput) -> Result<(), AccountError> {
        checked_current_password(&input.current_password)?;
        checked_credential_password(&input.new_password)?;
        checked_key(&input.key)?;
        let body = serde_json::json!({
            "currentPassword": input.current_password,
            "newPassword": input.new_password,
        });
        let reply = self.post(
            "/api/auth/change-password",
            &self.cmd_extra(&input.key),
            &body.to_string(),
        )?;
        operation_of(&root_of(&reply.body)?).ok_or_else(|| {
            AccountError::Unavailable("malformed password change in Account response".into())
        })
    }

    fn fetch_verify_password(
        &self,
        input: &VerifyPasswordInput,
    ) -> Result<SessionReceipt, AccountError> {
        checked_sign_in_password(&input.password)?;
        checked_key(&input.key)?;
        let body = serde_json::json!({ "password": input.password }).to_string();
        let reply = self.post(
            "/api/auth/verify-password",
            &self.cmd_extra(&input.key),
            &body,
        )?;
        let root = root_of(&reply.body)?;
        session_receipt_of(&root).ok_or_else(|| {
            AccountError::Unavailable(
                "malformed password confirmation in Account response".into(),
            )
        })
    }

    fn fetch_invitation(&self, token: &str) -> Result<Invitation, AccountError> {
        checked_token(token)?;
        let suffix = format!("/api/v1/account-invitations?token={}", escape(token));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        invitation_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed invitation in Account response".into())
        })
    }

    fn fetch_switcher(&self, workspace: Option<&str>) -> Result<SwitcherContext, AccountError> {
        let suffix = match workspace {
            None => "/api/v1/account/switcher-context".to_owned(),
            Some(key) => {
                if key.is_empty()
                    || key.encode_utf16().count() > 4096
                    || key.chars().any(char::is_control)
                {
                    return Err(AccountError::Invalid("Select a current workspace.".into()));
                }
                format!("/api/v1/account/switcher-context?workspace={}", escape(key))
            }
        };
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let parsed = switcher_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed role context in Account response".into())
        })?;
        let malformed = || {
            AccountError::Unavailable("malformed role context in Account response".into())
        };
        if let Some(selected) = &parsed.workspace {
            if !parsed
                .workspaces
                .iter()
                .any(|choice| choice.key == selected.key)
            {
                return Err(malformed());
            }
            if workspace.is_some_and(|key| key != selected.key) {
                return Err(malformed());
            }
        } else if !parsed.roles.is_empty() {
            return Err(malformed());
        }
        Ok(parsed)
    }

    fn fetch_select_role(&self, input: &RoleSelection) -> Result<RoleSelected, AccountError> {
        checked_role_selection(input)?;
        let body = serde_json::json!({
            "workspaceKey": input.workspace_key,
            "assignmentId": input.assignment_id,
            "revision": input.revision,
            "version": input.version.wire(),
            "accountKey": input.account_key,
        });
        let extra = vec![("idempotency-key".to_owned(), input.key.clone())];
        let reply = self.post("/api/v1/account/role-selection", &extra, &body.to_string())?;
        let data = data_of(&reply.body)?;
        selected_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed role selection in Account response".into())
        })
    }

    fn fetch_assignments(&self) -> Result<Vec<Assignment>, AccountError> {
        let slug = self
            .holding
            .as_deref()
            .filter(|slug| erpx_client::slug(slug))
            .ok_or_else(|| AccountError::Invalid("Open a workspace to view your access.".into()))?;
        let suffix = format!("/api/v1/holdings/{}/iam/my-access", escape(slug));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        assignments_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed assignments in Account response".into())
        })
    }

    fn fetch_access_reviews(&self) -> Result<AccessReviews, AccountError> {
        let slug = self.holding_slug()?;
        let suffix = format!("/api/v1/holdings/{}/iam/overview", escape(&slug));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        access_reviews_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed access reviews in Account response".into())
        })
    }

    fn fetch_start_access_review(
        &self,
        input: &AccessReviewStartInput,
    ) -> Result<AccessReviewReceipt, AccountError> {
        checked_access_review_start(input)?;
        let slug = self.holding_slug()?;
        let suffix = format!("/api/v1/holdings/{}/iam/access-reviews", escape(&slug));
        let body = serde_json::json!({
            "name": input.name,
            "dueAt": input.due_at,
            "reason": input.reason,
        });
        let extra = vec![("idempotency-key".to_owned(), input.key.clone())];
        let reply = self.post(&suffix, &extra, &body.to_string())?;
        let data = data_of(&reply.body)?;
        if !exact_keys(&data, &["id", "status", "version", "itemCount"])
            || data.get("status") != Some(&Value::String("open".to_owned()))
            || count_of(&data, "version") != Some(1)
            || count_of(&data, "itemCount").is_none_or(|count| count == 0)
        {
            return Err(AccountError::Unavailable(
                "malformed access review result in Account response".into(),
            ));
        }
        let id = text_of(&data, "id").filter(|value| valid_assignment_id(value)).ok_or_else(|| {
            AccountError::Unavailable("malformed access review result in Account response".into())
        })?;
        Ok(AccessReviewReceipt { id })
    }

    fn fetch_decide_access_review_item(
        &self,
        input: &AccessReviewDecisionInput,
    ) -> Result<AccessReviewReceipt, AccountError> {
        checked_access_review_decision(input)?;
        let slug = self.holding_slug()?;
        let suffix = format!(
            "/api/v1/holdings/{}/iam/access-review-items/{}/decide",
            escape(&slug),
            escape(&input.item_id)
        );
        let body = serde_json::json!({
            "expectedCampaignVersion": input.expected_campaign_version,
            "decision": input.decision,
            "reason": input.reason,
        });
        let extra = vec![("idempotency-key".to_owned(), input.key.clone())];
        let reply = self.post(&suffix, &extra, &body.to_string())?;
        let data = data_of(&reply.body)?;
        if !exact_keys(
            &data,
            &["id", "campaignId", "decision", "campaignStatus", "campaignVersion"],
        ) || text_of(&data, "id").as_deref() != Some(input.item_id.as_str())
            || text_of(&data, "campaignId").is_none_or(|value| !valid_assignment_id(&value))
            || text_of(&data, "decision").as_deref() != Some(input.decision.as_str())
            || !matches!(
                text_of(&data, "campaignStatus").as_deref(),
                Some("open" | "completed")
            )
            || count_of(&data, "campaignVersion") != Some(input.expected_campaign_version + 1)
        {
            return Err(AccountError::Unavailable(
                "malformed access review result in Account response".into(),
            ));
        }
        Ok(AccessReviewReceipt {
            id: input.item_id.clone(),
        })
    }

    fn fetch_cancel_access_review(
        &self,
        input: &AccessReviewCancelInput,
    ) -> Result<AccessReviewReceipt, AccountError> {
        checked_access_review_cancel(input)?;
        let slug = self.holding_slug()?;
        let suffix = format!(
            "/api/v1/holdings/{}/iam/access-reviews/{}/cancel",
            escape(&slug),
            escape(&input.campaign_id)
        );
        let body = serde_json::json!({
            "expectedVersion": input.expected_version,
            "reason": input.reason,
        });
        let extra = vec![("idempotency-key".to_owned(), input.key.clone())];
        let reply = self.post(&suffix, &extra, &body.to_string())?;
        let data = data_of(&reply.body)?;
        if !exact_keys(&data, &["id", "status", "version"])
            || text_of(&data, "id").as_deref() != Some(input.campaign_id.as_str())
            || data.get("status") != Some(&Value::String("cancelled".to_owned()))
            || count_of(&data, "version") != Some(input.expected_version + 1)
        {
            return Err(AccountError::Unavailable(
                "malformed access review result in Account response".into(),
            ));
        }
        Ok(AccessReviewReceipt {
            id: input.campaign_id.clone(),
        })
    }

    fn fetch_assignment(&self, id: &str) -> Result<Option<Assignment>, AccountError> {
        if !valid_assignment_id(id) {
            return Err(AccountError::Invalid("Select a current assignment.".into()));
        }
        let rows = self.fetch_assignments()?;
        Ok(rows.into_iter().find(|row| row.id == id))
    }

    fn fetch_invitations(
        &self,
        scope: &InvitationListScope,
    ) -> Result<Vec<InvitationListItem>, AccountError> {
        let invalid = || {
            AccountError::Invalid("Open a workspace to view activation invitations.".into())
        };
        let slug = self
            .holding
            .as_deref()
            .filter(|slug| erpx_client::slug(slug))
            .ok_or_else(invalid)?;
        if !valid_assignment_id(&scope.holding_id)
            || !valid_assignment_id(&scope.company_id)
            || scope
                .branch_id
                .as_deref()
                .is_some_and(|branch| !valid_assignment_id(branch))
        {
            return Err(invalid());
        }
        let suffix = format!("/api/v1/holdings/{}/account/invitations", escape(slug));
        let mut extra = vec![
            (
                "x-erpx-context-holding".to_owned(),
                scope.holding_id.clone(),
            ),
            (
                "x-erpx-context-company".to_owned(),
                scope.company_id.clone(),
            ),
        ];
        if let Some(branch) = &scope.branch_id {
            extra.push(("x-erpx-context-branch".to_owned(), branch.clone()));
        }
        let reply = self
            .get_with(&suffix, &extra)
            .map_err(FetchError::into_error)?;
        let root = root_of(&reply.body)?;
        invitation_list_of(&root).ok_or_else(|| {
            AccountError::Unavailable(
                "malformed activation invitations in Account response".into(),
            )
        })
    }

    fn holding_slug(&self) -> Result<String, AccountError> {
        self.holding
            .as_deref()
            .filter(|slug| erpx_client::slug(slug))
            .map(str::to_owned)
            .ok_or_else(|| AccountError::Invalid("Open a workspace to continue.".into()))
    }

    fn fetch_grant_directory(
        &self,
        input: &DirectoryGrantInput,
        invite: bool,
    ) -> Result<AccessReceipt, AccountError> {
        checked_directory_grant(input)?;
        let slug = self.holding_slug()?;
        let action = if invite { "invite" } else { "grant" };
        let suffix = format!(
            "/api/v1/holdings/{}/people/directory/{}/{action}",
            escape(&slug),
            escape(&input.person_id)
        );
        let body = serde_json::json!({
            "role": input.role,
            "scope": input.scope,
            "expiresAt": input.expires_at,
        });
        let extra = vec![("idempotency-key".to_owned(), input.key.clone())];
        let reply = self.post(&suffix, &extra, &body.to_string())?;
        let data = data_of(&reply.body)?;
        access_receipt_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed access result in Account response".into())
        })
    }

    fn fetch_revoke_directory(
        &self,
        input: &DirectoryRevokeInput,
    ) -> Result<AccessReceipt, AccountError> {
        checked_directory_revoke(input)?;
        let slug = self.holding_slug()?;
        let suffix = format!(
            "/api/v1/holdings/{}/people/directory/{}/revoke",
            escape(&slug),
            escape(&input.person_id)
        );
        let body = serde_json::json!({ "assignmentId": input.assignment_id });
        let extra = vec![("idempotency-key".to_owned(), input.key.clone())];
        let reply = self.post(&suffix, &extra, &body.to_string())?;
        let data = data_of(&reply.body)?;
        access_receipt_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed access result in Account response".into())
        })
    }

    fn fetch_invitation_action(
        &self,
        input: &InvitationActionInput,
    ) -> Result<AccessReceipt, AccountError> {
        checked_invitation_action(input)?;
        let slug = self.holding_slug()?;
        let action = if input.retry { "retry" } else { "revoke" };
        let suffix = format!(
            "/api/v1/holdings/{}/people/directory/{}/invitations/{}/{action}",
            escape(&slug),
            escape(&input.person_id),
            escape(&input.invitation_id)
        );
        let extra = vec![("idempotency-key".to_owned(), input.key.clone())];
        let reply = self.post(&suffix, &extra, "{}")?;
        let data = data_of(&reply.body)?;
        let want_status = if input.retry { "queued" } else { "revoked" };
        if !exact_keys(&data, &["id", "status"])
            || data.get("id") != Some(&Value::String(input.invitation_id.clone()))
            || data.get("status") != Some(&Value::String(want_status.to_owned())) {
            return Err(AccountError::Unavailable(
                "malformed invitation result in Account response".into(),
            ));
        }
        access_receipt_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed invitation result in Account response".into())
        })
    }

    fn fetch_revoke_company(
        &self,
        input: &CompanyRevokeInput,
    ) -> Result<AccessReceipt, AccountError> {
        checked_company_revoke(input)?;
        let slug = self.holding_slug()?;
        let suffix = format!("/api/v1/holdings/{}/beta/revoke", escape(&slug));
        let body = serde_json::json!({ "userId": input.user_id });
        let extra = vec![("idempotency-key".to_owned(), input.key.clone())];
        let reply = self.post(&suffix, &extra, &body.to_string())?;
        let data = data_of(&reply.body)?;
        access_receipt_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed company revocation in Account response".into())
        })
    }

    fn fetch_work_context(
        &self,
        query: &WorkContextQuery,
    ) -> Result<WorkContext, AccountError> {
        checked_work_context_query(query)?;
        let mut suffix = format!("/api/v1/account/work-context?from={}", escape(&query.from));
        if let Some(company_id) = &query.company_id {
            suffix.push_str(&format!("&companyId={}", escape(company_id)));
        }
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let parsed = work_context_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed work context in Account response".into())
        })?;
        let malformed = || {
            AccountError::Unavailable("malformed work context in Account response".into())
        };
        let want_from = query.from.split(['?', '#']).next().unwrap_or(&query.from);
        let got_from = parsed.from.split(['?', '#']).next().unwrap_or(&parsed.from);
        if !work_from_ok(&parsed.from) || got_from != want_from {
            return Err(malformed());
        }
        if let Some(company_id) = &query.company_id {
            let bound = match &parsed.current {
                Some(WorkCurrent::Platform) => {
                    want_from.starts_with("/platform/")
                        && parsed
                            .context
                            .as_ref()
                            .is_none_or(|reference| reference.company_id == "platform")
                }
                Some(WorkCurrent::Holding {
                    company_id: current, ..
                })
                | Some(WorkCurrent::Branch {
                    company_id: current, ..
                })
                | Some(WorkCurrent::Department {
                    company_id: current, ..
                }) => {
                    parsed
                        .context
                        .as_ref()
                        .is_none_or(|reference| &reference.company_id == company_id)
                        && current.as_str() == company_id.as_str()
                }
                None => parsed
                    .context
                    .as_ref()
                    .is_none_or(|reference| &reference.company_id == company_id),
            };
            if !bound {
                return Err(malformed());
            }
        }
        Ok(parsed)
    }

    fn fetch_quick(
        &self,
        area: QuickArea,
        from: Option<&str>,
    ) -> Result<QuickAccess, AccountError> {
        let suffix = quick_suffix(area, from)?;
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        quick_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed quick access in Account response".into())
        })
    }

    fn fetch_save_quick(&self, input: &QuickSave) -> Result<QuickAccess, AccountError> {
        checked_quick_save(input)?;
        let suffix = quick_suffix(input.area, input.from.as_deref())?;
        let body = serde_json::json!({
            "pinnedIds": input.pinned_ids,
            "expectedVersion": input.expected_version,
        });
        let extra = vec![("idempotency-key".to_owned(), input.key.clone())];
        let reply = self.post(&suffix, &extra, &body.to_string())?;
        let data = data_of(&reply.body)?;
        let saved = quick_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed quick access in Account response".into())
        })?;
        if saved.pinned_ids != input.pinned_ids {
            return Err(AccountError::Unavailable(
                "malformed quick access in Account response".into(),
            ));
        }
        Ok(saved)
    }

    fn time_slug(&self) -> Result<String, AccountError> {
        self.holding
            .as_deref()
            .filter(|slug| erpx_client::slug(slug))
            .map(str::to_owned)
            .ok_or_else(|| {
                AccountError::Invalid("Open a workspace to read your time settings.".into())
            })
    }

    fn time_suffix(&self) -> Result<String, AccountError> {
        let slug = self.time_slug()?;
        Ok(format!(
            "/api/v1/holdings/{}/account/time-preference",
            escape(&slug)
        ))
    }

    fn fetch_time_preference(&self, user_id: &str) -> Result<TimePreference, AccountError> {
        if !valid_time_user(user_id) {
            return Err(AccountError::Invalid(
                "Sign in to read your time settings.".into(),
            ));
        }
        let suffix = self.time_suffix()?;
        let extra = vec![("x-erpx-context-user".to_owned(), user_id.to_owned())];
        let reply = self
            .get_with(&suffix, &extra)
            .map_err(FetchError::into_error)?;
        let root = root_of(&reply.body)?;
        time_preference_of(&root).ok_or_else(|| {
            AccountError::Unavailable("malformed time preference in Account response".into())
        })
    }

    fn fetch_save_time_preference(
        &self,
        input: &TimePreferenceSave,
    ) -> Result<TimePreference, AccountError> {
        checked_time_save(input)?;
        let suffix = self.time_suffix()?;
        let body = serde_json::json!({
            "userId": input.user_id,
            "mode": input.mode,
            "timeZone": input.time_zone,
            "hourCycle": input.hour_cycle,
            "version": input.expected_version,
        });
        let mut extra = vec![
            ("idempotency-key".to_owned(), input.key.clone()),
            ("x-erpx-context-user".to_owned(), input.user_id.clone()),
        ];
        if !self
            .send_headers()
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("origin"))
        {
            if let Some(origin) = origin_of(&self.base) {
                extra.push(("origin".to_owned(), origin));
            }
        }
        let reply = self.post(&suffix, &extra, &body.to_string())?;
        let root = root_of(&reply.body)?;
        let saved = time_preference_of(&root).ok_or_else(|| {
            AccountError::Unavailable("malformed time preference in Account response".into())
        })?;
        if saved.mode != input.mode
            || saved.time_zone != input.time_zone
            || saved.hour_cycle != input.hour_cycle
            || saved.version != input.expected_version + 1
        {
            return Err(AccountError::Unavailable(
                "malformed time preference in Account response".into(),
            ));
        }
        Ok(saved)
    }
}

enum FetchError {
    Transport(String),
    Http { status: u16, message: String },
}

impl FetchError {
    fn into_error(self) -> AccountError {
        match self {
            FetchError::Transport(message) => AccountError::Unavailable(message),
            FetchError::Http { status, message } => match status {
                401 | 403 => AccountError::Unauthorized,
                404 => AccountError::NotFound,
                409 => AccountError::Conflict(message),
                400 | 422 => AccountError::Invalid(message),
                _ => AccountError::Unavailable(message),
            },
        }
    }
}

fn checked_profile_save(input: &ProfileSave) -> Result<String, AccountError> {
    let invalid = || AccountError::Invalid("Review your name, language and theme.".into());
    let name = input.name.trim();
    let name_ok = !name.is_empty()
        && name.chars().count() <= 160
        && !name
            .chars()
            .any(|character| character <= '\u{1f}' || character == '\u{7f}');
    let expected_ok = input.expected_name.chars().count() <= 160;
    let language_ok = matches!(input.language.as_str(), "en" | "th");
    let appearance_ok = matches!(input.appearance.as_str(), "system" | "light" | "dark");
    let version_ok = (0..=9_007_199_254_740_991).contains(&input.expected_version);
    if !opaque_handle(&input.account_key)
        || !name_ok
        || !expected_ok
        || !language_ok
        || !appearance_ok
        || !version_ok
        || !erpx_client::wire::valid_command_key(&input.key)
    {
        return Err(invalid());
    }
    Ok(name.to_owned())
}

fn checked_token(token: &str) -> Result<(), AccountError> {
    if token.is_empty() {
        return Err(AccountError::Invalid("invitation token is required".into()));
    }
    if token.len() > 4096 || token.chars().any(char::is_control) {
        return Err(AccountError::Invalid(
            "Use the current invitation link.".into(),
        ));
    }
    Ok(())
}

fn valid_assignment_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn opaque_handle(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn trim_reason(reason: &str) -> &str {
    reason.trim_matches(|c: char| {
        matches!(c, '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
    })
}

pub fn reason_chars(reason: &str) -> usize {
    trim_reason(reason).encode_utf16().count()
}

fn checked_revoke(input: &RevokeInput) -> Result<String, AccountError> {
    let invalid = || AccountError::Invalid("Review your captured security request.".into());
    let key_ok = (8..=128).contains(&input.key.len())
        && input
            .key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'-'));
    let reason = trim_reason(&input.reason);
    let scope_ok = match input.scope {
        RevokeScope::Family => input.family.as_deref().is_some_and(opaque_handle),
        RevokeScope::All => input.family.is_none(),
    };
    if !key_ok
        || !opaque_handle(&input.account_key)
        || !opaque_handle(&input.expected_revision)
        || !(3..=1000).contains(&reason.encode_utf16().count())
        || !scope_ok
    {
        return Err(invalid());
    }
    Ok(reason.to_owned())
}

fn valid_code(code: &str) -> bool {
    code.chars().count() == 6 && code.bytes().all(|byte| byte.is_ascii_digit())
}

fn valid_device_revision(value: i64) -> bool {
    (0..=9_007_199_254_740_991).contains(&value)
}

fn valid_device_handle(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(index, byte)| match index {
        8 | 13 | 18 | 23 => *byte == b'-',
        14 => *byte == b'4',
        19 => matches!(byte, b'8' | b'9' | b'a' | b'b'),
        _ => matches!(byte, b'0'..=b'9' | b'a'..=b'f'),
    })
}

fn checked_emergency(input: &EmergencyInput) -> Result<String, AccountError> {
    let invalid = || AccountError::Invalid("Review your temporary access request.".into());
    let company_ok = !input.company_id.is_empty() && input.company_id.chars().count() <= 160;
    let holding_ok = match &input.holding_slug {
        None => true,
        Some(slug) => !slug.is_empty() && slug.chars().count() <= 120,
    };
    let reason = trim_reason(&input.reason);
    if !company_ok
        || !holding_ok
        || !(10..=1000).contains(&reason.encode_utf16().count())
        || !erpx_client::wire::valid_command_key(&input.key)
    {
        return Err(invalid());
    }
    Ok(reason.to_owned())
}

fn emergency_extra(input: &EmergencyInput) -> Vec<(String, String)> {
    vec![("idempotency-key".to_owned(), input.key.clone())]
}

fn emergency_body(input: &EmergencyInput, reason: &str) -> String {
    let mut body = serde_json::json!({
        "companyId": input.company_id,
        "reason": reason,
    });
    if let Some(slug) = &input.holding_slug {
        body["holdingSlug"] = Value::String(slug.clone());
    }
    body.to_string()
}

fn enrollment_of(data: &Value) -> Option<MfaEnrollment> {
    let secret = text_of(data, "secret")?;
    if secret.len() != 32
        || !secret
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || matches!(byte, b'2'..=b'7'))
    {
        return None;
    }
    let uri = text_of(data, "uri")?;
    let rest = uri.strip_prefix("otpauth://totp/ERPX:")?;
    if uri.len() > 2048 || uri.contains('#') {
        return None;
    }
    let (label, query) = rest.split_once('?')?;
    if label.is_empty() || label.contains('/') {
        return None;
    }
    let mut params: Vec<(&str, &str)> = Vec::new();
    for pair in query.split('&') {
        params.push(pair.split_once('=')?);
    }
    if params.len() != 5 {
        return None;
    }
    let get = |name: &str| {
        params
            .iter()
            .find(|(seen, _)| *seen == name)
            .map(|(_, value)| *value)
    };
    if get("secret") != Some(secret.as_str())
        || get("issuer") != Some("ERPX")
        || get("algorithm") != Some("SHA1")
        || get("digits") != Some("6")
        || get("period") != Some("30")
    {
        return None;
    }
    Some(MfaEnrollment { secret, uri })
}

fn verified_of(data: &Value) -> Option<MfaVerified> {
    Some(MfaVerified {
        verified_until: count_of(data, "verifiedUntil")?,
    })
}

fn emergency_row_of(row: &Value) -> Option<EmergencyAccessRow> {
    let holding_slug = match row.get("holdingSlug")? {
        Value::Null => None,
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        _ => return None,
    };
    Some(EmergencyAccessRow {
        company_id: non_empty_of(row, "companyId")?,
        holding_slug,
        scope_label: non_empty_of(row, "scopeLabel")?,
        reason: text_of(row, "reason")?,
        expires_at: count_of(row, "expiresAt")?,
    })
}

fn emergency_of(data: &Value) -> Option<EmergencyStatus> {
    let rows = data.get("access")?.as_array()?;
    let mut access = Vec::with_capacity(rows.len());
    for row in rows {
        access.push(emergency_row_of(row)?);
    }
    for (index, row) in access.iter().enumerate() {
        if access[..index]
            .iter()
            .any(|seen| seen.company_id == row.company_id && seen.holding_slug == row.holding_slug)
        {
            return None;
        }
    }
    Some(EmergencyStatus {
        access,
        unavailable_scopes: strings_of(data, "unavailableScopes")?,
    })
}

fn activated_of(data: &Value) -> Option<EmergencyActivated> {
    Some(EmergencyActivated {
        expires_at: count_of(data, "expiresAt")?,
        message: non_empty_of(data, "message")?,
    })
}

fn emergency_revoked_of(data: &Value) -> Option<EmergencyRevoked> {
    let revoked = data.get("revoked")?.as_bool()?;
    if !revoked {
        return None;
    }
    Some(EmergencyRevoked {
        revoked,
        message: non_empty_of(data, "message")?,
    })
}

fn exact_keys(row: &Value, keys: &[&str]) -> bool {
    let Some(map) = row.as_object() else {
        return false;
    };
    map.len() == keys.len() && keys.iter().all(|key| map.contains_key(*key))
}

fn bounded_text_of(row: &Value, key: &str) -> Option<String> {
    let value = text_of(row, key)?;
    (1..=4096)
        .contains(&value.encode_utf16().count())
        .then_some(value)
}

fn device_account_of(row: &Value) -> Option<DeviceAccount> {
    if !exact_keys(row, &["handle", "name", "email", "image", "current"]) {
        return None;
    }
    let handle = text_of(row, "handle")?;
    if !valid_device_handle(&handle) {
        return None;
    }
    let image = match row.get("image")? {
        Value::Null => None,
        Value::String(_) => Some(bounded_text_of(row, "image")?),
        _ => return None,
    };
    Some(DeviceAccount {
        handle,
        name: bounded_text_of(row, "name")?,
        email: bounded_text_of(row, "email")?,
        image,
        current: row.get("current")?.as_bool()?,
    })
}

fn devices_of(data: &Value) -> Option<DeviceAccounts> {
    if !exact_keys(data, &["initialized", "revision", "maximum", "accounts"]) {
        return None;
    }
    if count_of(data, "maximum")? != 5 {
        return None;
    }
    let rows = data.get("accounts")?.as_array()?;
    if rows.len() > 5 {
        return None;
    }
    let mut accounts = Vec::with_capacity(rows.len());
    for row in rows {
        accounts.push(device_account_of(row)?);
    }
    for (index, account) in accounts.iter().enumerate() {
        if accounts[..index]
            .iter()
            .any(|seen| seen.handle == account.handle)
        {
            return None;
        }
    }
    if accounts.iter().filter(|account| account.current).count() > 1 {
        return None;
    }
    Some(DeviceAccounts {
        initialized: data.get("initialized")?.as_bool()?,
        revision: count_of(data, "revision")?,
        maximum: 5,
        accounts,
    })
}

fn checked_key(key: &str) -> Result<(), AccountError> {
    if erpx_client::wire::valid_command_key(key) {
        Ok(())
    } else {
        Err(AccountError::Invalid("Review your request.".into()))
    }
}

fn valid_email(value: &str) -> bool {
    if !value.is_ascii() {
        return false;
    }
    let value = value.trim().to_lowercase();
    let mut pieces = value.split('@');
    let local = pieces.next().unwrap_or_default();
    let domain = pieces.next().unwrap_or_default();
    if value.len() > 320
        || local.is_empty()
        || local.len() > 64
        || domain.is_empty()
        || !domain.contains('.')
        || pieces.next().is_some()
        || value.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let local_allowed =
        |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'\'' | b'+' | b'-');
    let local_valid = local
        .split('.')
        .all(|piece| !piece.is_empty() && piece.bytes().all(local_allowed))
        && local
            .as_bytes()
            .last()
            .is_some_and(|byte| local_allowed(*byte) && *byte != b'\'');
    let mut labels = domain.rsplit('.');
    let top = labels.next().unwrap_or_default();
    let tail = labels.collect::<Vec<_>>();
    local_valid
        && top.len() >= 2
        && top.bytes().all(|byte| byte.is_ascii_alphabetic())
        && !tail.is_empty()
        && tail.iter().all(|label| {
            !label.is_empty()
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn checked_email(email: &str) -> Result<String, AccountError> {
    if valid_email(email) {
        Ok(email.trim().to_lowercase())
    } else {
        Err(AccountError::Invalid("Enter a valid email address.".into()))
    }
}

fn checked_credential_password(password: &str) -> Result<(), AccountError> {
    let units = password.encode_utf16().count();
    if units < 12 {
        return Err(AccountError::Invalid("Use at least 12 characters.".into()));
    }
    if units > 128 {
        return Err(AccountError::Invalid(
            "Use a password of at most 128 characters.".into(),
        ));
    }
    Ok(())
}

fn checked_signup_name(name: &str) -> Result<String, AccountError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || trimmed.chars().any(char::is_control)
    {
        Err(AccountError::Invalid(
            "Enter a name of at most 100 characters.".into(),
        ))
    } else {
        Ok(trimmed.to_owned())
    }
}

fn checked_current_password(password: &str) -> Result<(), AccountError> {
    if password.is_empty() || password.encode_utf16().count() > 128 || password.len() > 4096 {
        Err(AccountError::Invalid("Enter your current password.".into()))
    } else {
        Ok(())
    }
}

fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(|byte| byte.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(-1);
    let month: i64 = value[5..7].parse().unwrap_or(0);
    let day: i64 = value[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    day <= days
}

fn checked_directory_grant(input: &DirectoryGrantInput) -> Result<(), AccountError> {
    let invalid = || AccountError::Invalid("Review the role, scope and expiry date.".into());
    if !valid_assignment_id(&input.person_id)
        || !BUSINESS_ROLES.contains(&input.role.as_str())
        || !matches!(input.scope.as_str(), "holding" | "branch" | "department")
        || !valid_iso_date(&input.expires_at)
        || (input.role == "it_admin" && input.scope != "holding")
    {
        return Err(invalid());
    }
    checked_key(&input.key)
}

fn checked_directory_revoke(input: &DirectoryRevokeInput) -> Result<(), AccountError> {
    if !valid_assignment_id(&input.person_id) || !valid_assignment_id(&input.assignment_id) {
        return Err(AccountError::Invalid("Select a current assignment.".into()));
    }
    checked_key(&input.key)
}

fn checked_invitation_action(input: &InvitationActionInput) -> Result<(), AccountError> {
    if !valid_assignment_id(&input.person_id) || !valid_assignment_id(&input.invitation_id) {
        return Err(AccountError::Invalid("Select a current invitation.".into()));
    }
    checked_key(&input.key)
}

fn checked_company_revoke(input: &CompanyRevokeInput) -> Result<(), AccountError> {
    let user = trim_reason(&input.user_id);
    if user.is_empty() || user.encode_utf16().count() > 200 {
        return Err(AccountError::Invalid("Select a current employee account.".into()));
    }
    checked_key(&input.key)
}

fn checked_review_reason(reason: &str) -> Result<(), AccountError> {
    let trimmed = trim_reason(reason);
    let count = trimmed.encode_utf16().count();
    if !(3..=1000).contains(&count) || trimmed.chars().any(char::is_control) {
        return Err(AccountError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    }
    Ok(())
}

fn checked_access_review_start(input: &AccessReviewStartInput) -> Result<(), AccountError> {
    let name = trim_reason(&input.name);
    let count = name.encode_utf16().count();
    if !(3..=120).contains(&count)
        || name.chars().any(char::is_control)
        || !(1..=9_007_199_254_740_991).contains(&input.due_at)
    {
        return Err(AccountError::Invalid(
            "Review the campaign name and due date.".into(),
        ));
    }
    checked_review_reason(&input.reason)?;
    checked_key(&input.key)
}

fn checked_access_review_decision(
    input: &AccessReviewDecisionInput,
) -> Result<(), AccountError> {
    if !valid_assignment_id(&input.item_id)
        || !(1..=1_000_000_000).contains(&input.expected_campaign_version)
        || !matches!(input.decision.as_str(), "keep" | "revoke")
    {
        return Err(AccountError::Invalid(
            "Review the certification decision.".into(),
        ));
    }
    checked_review_reason(&input.reason)?;
    checked_key(&input.key)
}

fn checked_access_review_cancel(input: &AccessReviewCancelInput) -> Result<(), AccountError> {
    if !valid_assignment_id(&input.campaign_id)
        || !(1..=1_000_000_000).contains(&input.expected_version)
    {
        return Err(AccountError::Invalid(
            "Review the campaign to cancel.".into(),
        ));
    }
    checked_review_reason(&input.reason)?;
    checked_key(&input.key)
}

fn access_review_campaign_of(row: &Value) -> Option<AccessReviewCampaign> {
    let id = text_of(row, "id")?;
    let name = text_of(row, "name")?;
    let created_by = text_of(row, "created_by")?;
    let version = count_of(row, "version")?;
    if !valid_assignment_id(&id)
        || !valid_assignment_id(&created_by)
        || name.trim().is_empty()
        || name.encode_utf16().count() > 300
        || !(1..=1_000_000_000).contains(&version)
        || !matches!(text_of(row, "status").as_deref(), Some("open" | "completed" | "cancelled"))
    {
        return None;
    }
    Some(AccessReviewCampaign {
        id,
        name,
        due_at: count_of(row, "due_at")?,
        status: text_of(row, "status")?,
        version,
        created_by,
        reason: text_of(row, "reason").unwrap_or_default(),
    })
}

fn access_review_item_of(row: &Value) -> Option<AccessReviewItem> {
    let id = text_of(row, "id")?;
    let campaign_id = text_of(row, "campaign_id")?;
    let user_id = text_of(row, "user_id")?;
    let role = text_of(row, "role")?;
    let scope_node_id = match row.get("scope_node_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if valid_assignment_id(value) => Some(value.clone()),
        _ => return None,
    };
    let decision_reason = match row.get("decision_reason") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if value.encode_utf16().count() <= 1000 => Some(value.clone()),
        _ => return None,
    };
    if !valid_assignment_id(&id)
        || !valid_assignment_id(&campaign_id)
        || !valid_assignment_id(&user_id)
        || role.trim().is_empty()
        || role.encode_utf16().count() > 200
        || !matches!(
            text_of(row, "scope_kind").as_deref(),
            Some("holding" | "branch" | "department" | "platform")
        )
        || text_of(row, "source").is_none_or(|value| {
            value.trim().is_empty() || value.encode_utf16().count() > 200
        })
        || !matches!(text_of(row, "decision").as_deref(), Some("pending" | "keep" | "revoke"))
    {
        return None;
    }
    Some(AccessReviewItem {
        id,
        campaign_id,
        user_id,
        user_name: None,
        role,
        scope_kind: text_of(row, "scope_kind")?,
        scope_node_id,
        source: text_of(row, "source")?,
        valid_until: count_of(row, "valid_until")?,
        decision: text_of(row, "decision")?,
        decision_reason,
    })
}

fn access_reviews_of(data: &Value) -> Option<AccessReviews> {
    let campaign_rows = data.get("accessReviewCampaigns")?.as_array()?;
    let item_rows = data.get("accessReviewItems")?.as_array()?;
    let current_user_id = text_of(data, "currentUserId")?;
    if !valid_assignment_id(&current_user_id) {
        return None;
    }
    let mut campaigns = Vec::with_capacity(campaign_rows.len());
    for row in campaign_rows {
        let campaign = access_review_campaign_of(row)?;
        if campaigns.iter().any(|seen: &AccessReviewCampaign| seen.id == campaign.id) {
            return None;
        }
        campaigns.push(campaign);
    }
    let names: Vec<(String, String)> = data
        .get("users")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let id = text_of(row, "id")?;
                    let name = text_of(row, "name")?;
                    (valid_assignment_id(&id)
                        && !name.trim().is_empty()
                        && name.chars().count() <= 500)
                        .then_some((id, name))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut items = Vec::with_capacity(item_rows.len());
    for row in item_rows {
        let mut item = access_review_item_of(row)?;
        if items.iter().any(|seen: &AccessReviewItem| seen.id == item.id)
            || !campaigns.iter().any(|campaign| campaign.id == item.campaign_id)
        {
            return None;
        }
        item.user_name = names
            .iter()
            .find(|(id, _)| id == &item.user_id)
            .map(|(_, name)| name.clone());
        items.push(item);
    }
    let person_user_ids = match data.get("personUserIds") {
        None | Some(Value::Null) => vec![current_user_id.clone()],
        Some(_) => {
            let ids = strings_of(data, "personUserIds")?;
            if ids.is_empty()
                || !ids.iter().all(|id| valid_assignment_id(id))
                || !ids.contains(&current_user_id)
            {
                return None;
            }
            ids
        }
    };
    let permissions = strings_of(data, "permissions").unwrap_or_default();
    let platform = data.get("platform") == Some(&Value::Bool(true));
    let scope_kind = match data.get("scopeKind") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value))
            if matches!(value.as_str(), "holding" | "branch" | "department" | "platform") =>
        {
            value.clone()
        }
        _ => return None,
    };
    Some(AccessReviews {
        campaigns,
        items,
        current_user_id,
        person_user_ids,
        evaluated_at: count_of(data, "evaluatedAt")?,
        can_review: !platform
            && scope_kind == "holding"
            && permissions.iter().any(|permission| permission == "iam.review"),
        scope_kind,
    })
}

fn access_receipt_of(data: &Value) -> Option<AccessReceipt> {
    let object = data.as_object()?;
    let opt_bounded = |key: &str| -> Option<Option<String>> {
        match object.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(Value::String(text)) if !text.is_empty() && text.chars().count() <= 500 => {
                Some(Some(text.clone()))
            }
            Some(_) => None,
        }
    };
    Some(AccessReceipt {
        message: opt_bounded("message")?,
        token: opt_bounded("token")?,
        id: opt_bounded("id")?,
    })
}

fn checked_join(input: &JoinInput) -> Result<(), AccountError> {
    let invalid = || AccountError::Invalid("Open the current invitation link.".into());
    let holding_ok = (1..=50).contains(&input.holding.encode_utf16().count());
    let token_ok = input.token.encode_utf16().count() == 64;
    if holding_ok && token_ok {
        checked_key(&input.key)
    } else {
        Err(invalid())
    }
}

fn operation_of(root: &Value) -> Option<()> {
    (exact_keys(root, &["status"]) && root.get("status") == Some(&Value::Bool(true))).then_some(())
}

fn checked_session_revoke(input: &SessionRevoke) -> Result<(), AccountError> {
    if erpx_client::wire::valid_command_key(&input.key) {
        Ok(())
    } else {
        Err(AccountError::Invalid("Review your sign-in request.".into()))
    }
}

fn checked_profile_image(input: &ProfileImageUpdate) -> Result<(), AccountError> {
    checked_key(&input.key)?;
    if let Some(image) = &input.image {
        let units = image.encode_utf16().count();
        if !(1..=4096).contains(&units) || image.contains('\0') {
            return Err(AccountError::Invalid(
                "Review your profile image.".into(),
            ));
        }
    }
    Ok(())
}

fn checked_sign_in_body(input: &SignInInput) -> Result<Value, AccountError> {
    let email = checked_email(&input.email)?;
    checked_sign_in_password(&input.password)?;
    if input
        .revision
        .is_some_and(|value| !valid_device_revision(value))
    {
        return Err(AccountError::Invalid(
            "Review your current saved accounts.".into(),
        ));
    }
    if let Some(callback_url) = &input.callback_url {
        checked_return_path(callback_url).map_err(|_| {
            AccountError::Invalid("Choose a relative Account return path.".into())
        })?;
    }
    checked_key(&input.key)?;
    let mut body = serde_json::json!({ "email": email, "password": input.password });
    if let Some(revision) = input.revision {
        body["revision"] = Value::Number(revision.into());
    }
    if let Some(callback_url) = &input.callback_url {
        body["callbackURL"] = Value::String(callback_url.clone());
    }
    if let Some(remember_me) = input.remember_me {
        body["rememberMe"] = Value::Bool(remember_me);
    }
    Ok(body)
}

fn checked_sign_in_password(password: &str) -> Result<(), AccountError> {
    if password.encode_utf16().count() > 128 {
        return Err(AccountError::Invalid(
            "Use a password of at most 128 characters.".into(),
        ));
    }
    if password.is_empty() || password.len() > 4096 {
        return Err(AccountError::Invalid(
            "Enter a password of at most 4096 bytes.".into(),
        ));
    }
    Ok(())
}

fn checked_return_path(value: &str) -> Result<(), AccountError> {
    let relative = || AccountError::Invalid("Choose a relative Account return path.".into());
    let valid = || AccountError::Invalid("Choose a valid Account return path.".into());
    let raw_ok = value.encode_utf16().count() <= 4096
        && value.starts_with('/')
        && !value.starts_with("//")
        && !value.chars().any(|character| {
            matches!(
                character,
                '\\' | '\u{0000}'..='\u{001f}'
                    | '\u{007f}'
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
        });
    if !raw_ok {
        return Err(relative());
    }
    let bytes = value.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(valid());
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                .ok()
                .and_then(|part| u8::from_str_radix(part, 16).ok())
                .ok_or_else(valid)?;
            decoded.push(hex);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    let decoded = String::from_utf8(decoded).map_err(|_| valid())?;
    let decoded_ok = !decoded.starts_with("//")
        && !decoded
            .chars()
            .any(|character| matches!(character, '\\' | '\u{0000}'..='\u{001f}' | '\u{007f}'));
    if decoded_ok {
        Ok(())
    } else {
        Err(valid())
    }
}

pub fn valid_return_path(value: &str) -> bool {
    checked_return_path(value).is_ok()
}

fn valid_connection_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    let shaped = bytes.iter().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            *byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    });
    if !shaped {
        return false;
    }
    value.eq_ignore_ascii_case("00000000-0000-0000-0000-000000000000")
        || value == "ffffffff-ffff-ffff-ffff-ffffffffffff"
        || (matches!(bytes[14], b'1'..=b'8')
            && matches!(bytes[19], b'8' | b'9' | b'a' | b'A' | b'b' | b'B'))
}

fn checked_directory_sign_in(input: &DirectorySignInInput) -> Result<(), AccountError> {
    if !valid_connection_uuid(&input.connection_id) {
        return Err(AccountError::Invalid(
            "Choose an approved directory connection.".into(),
        ));
    }
    if input.username.is_empty() || input.username.encode_utf16().count() > 200 {
        return Err(AccountError::Invalid(
            "Enter your directory credentials.".into(),
        ));
    }
    if input.password.is_empty() || input.password.encode_utf16().count() > 1024 {
        return Err(AccountError::Invalid(
            "Enter your directory credentials.".into(),
        ));
    }
    if input
        .revision
        .is_some_and(|value| !valid_device_revision(value))
    {
        return Err(AccountError::Invalid(
            "Review your current saved accounts.".into(),
        ));
    }
    checked_key(&input.key)
}

fn directory_receipt_of(root: &Value) -> Option<DirectoryReceipt> {
    (exact_keys(root, &["success"]) && root.get("success") == Some(&Value::Bool(true)))
        .then_some(DirectoryReceipt { success: true })
}

fn signed_user_of(root: &Value) -> Option<SignedUser> {
    if !exact_keys(root, &["user"]) {
        return None;
    }
    let user = root.get("user")?;
    if !exact_keys(user, &["id", "name", "email", "emailVerified", "image"]) {
        return None;
    }
    let image = match user.get("image")? {
        Value::Null => None,
        Value::String(_) => Some(bounded_text_of(user, "image")?),
        _ => return None,
    };
    Some(SignedUser {
        id: session_id_of(user, "id")?,
        name: bounded_text_of(user, "name")?,
        email: bounded_text_of(user, "email")?,
        email_verified: user.get("emailVerified")?.as_bool()?,
        image,
    })
}

fn valid_session_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    (20..=64).contains(&bytes.len())
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && value.contains('T')
        && bytes.iter().enumerate().all(|(index, byte)| {
            matches!(index, 4 | 7 | 10)
                || byte.is_ascii_digit()
                || matches!(byte, b'.' | b':' | b'+' | b'-' | b'Z')
        })
}

fn session_id_of(row: &Value, key: &str) -> Option<String> {
    let value = text_of(row, key)?;
    (!value.is_empty() && value.len() <= 200 && !value.chars().any(char::is_control))
        .then_some(value)
}

fn session_text_of(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key)? {
        Value::Null => Some(None),
        Value::String(text) => {
            (text.len() <= 1024 && !text.chars().any(char::is_control)).then(|| Some(text.clone()))
        }
        _ => None,
    }
}

fn listed_session_of(row: &Value) -> Option<ListedSession> {
    if !exact_keys(
        row,
        &[
            "id",
            "userId",
            "expiresAt",
            "createdAt",
            "updatedAt",
            "ipAddress",
            "userAgent",
        ],
    ) {
        return None;
    }
    let expires_at = text_of(row, "expiresAt")?;
    let created_at = text_of(row, "createdAt")?;
    let updated_at = text_of(row, "updatedAt")?;
    if !valid_session_date(&expires_at)
        || !valid_session_date(&created_at)
        || !valid_session_date(&updated_at)
    {
        return None;
    }
    Some(ListedSession {
        id: session_id_of(row, "id")?,
        user_id: session_id_of(row, "userId")?,
        expires_at,
        created_at,
        updated_at,
        ip_address: session_text_of(row, "ipAddress")?,
        user_agent: session_text_of(row, "userAgent")?,
    })
}

fn sessions_of(root: &Value) -> Option<Vec<ListedSession>> {
    let rows = root.as_array()?;
    if rows.len() > 2000 {
        return None;
    }
    let mut sessions = Vec::with_capacity(rows.len());
    for row in rows {
        sessions.push(listed_session_of(row)?);
    }
    for (index, session) in sessions.iter().enumerate() {
        if sessions[..index]
            .iter()
            .any(|seen| seen.id == session.id || seen.user_id != session.user_id)
        {
            return None;
        }
    }
    Some(sessions)
}

fn session_receipt_of(root: &Value) -> Option<SessionReceipt> {
    if !exact_keys(root, &["status"]) {
        return None;
    }
    let status = root.get("status")?.as_bool()?;
    status.then_some(SessionReceipt { status })
}

fn current_session_of(root: &Value) -> Option<SessionInfo> {
    if !exact_keys(root, &["session", "user"]) {
        return None;
    }
    let session = root.get("session")?;
    let user = root.get("user")?;
    if !exact_keys(
        session,
        &["id", "userId", "expiresAt", "createdAt", "updatedAt"],
    ) || !exact_keys(user, &["id", "name", "email", "emailVerified", "image"])
    {
        return None;
    }
    let user_id = session_id_of(user, "id")?;
    if session_id_of(session, "userId")? != user_id {
        return None;
    }
    let expires_at = text_of(session, "expiresAt")?;
    let created_at = text_of(session, "createdAt")?;
    let updated_at = text_of(session, "updatedAt")?;
    if !valid_session_date(&expires_at)
        || !valid_session_date(&created_at)
        || !valid_session_date(&updated_at)
    {
        return None;
    }
    let image = match user.get("image")? {
        Value::Null => None,
        Value::String(_) => Some(bounded_text_of(user, "image")?),
        _ => return None,
    };
    Some(SessionInfo {
        user_id,
        name: bounded_text_of(user, "name")?,
        email: bounded_text_of(user, "email")?,
        email_verified: user.get("emailVerified")?.as_bool()?,
        image,
        session_id: session_id_of(session, "id")?,
        expires_at,
        created_at,
        updated_at,
    })
}

fn revoked_of(data: &Value) -> Option<Revoked> {
    let revoked = data.get("revoked")?.as_bool()?;
    if !revoked {
        return None;
    }
    Some(Revoked {
        revoked,
        count: count_of(data, "count")?,
        reauthenticate: data.get("reauthenticate")?.as_bool()?,
    })
}

fn text_of(row: &Value, key: &str) -> Option<String> {
    erpx_client::wire::text_of(row, key).map(str::to_owned)
}

fn non_empty_of(row: &Value, key: &str) -> Option<String> {
    let value = text_of(row, key)?;
    if value.is_empty() {
        return None;
    }
    Some(value)
}

fn count_of(row: &Value, key: &str) -> Option<i64> {
    row.get(key)?
        .as_i64()
        .filter(|value| (0..=9_007_199_254_740_991).contains(value))
}

fn strings_of(row: &Value, key: &str) -> Option<Vec<String>> {
    let values = row.get(key)?.as_array()?;
    let mut out = Vec::with_capacity(values.len());
    for value in values {
        out.push(value.as_str()?.to_owned());
    }
    Some(out)
}

fn profile_of(data: &Value) -> Option<Profile> {
    let preferences = data.get("preferences")?;
    Some(Profile {
        name: non_empty_of(data, "name")?,
        email: non_empty_of(data, "email")?,
        language: non_empty_of(preferences, "language")?,
        appearance: non_empty_of(preferences, "appearance")?,
        version: count_of(preferences, "version")?,
    })
}

fn family_of(row: &Value) -> Option<Family> {
    let user_agent = match row.get("userAgent")? {
        Value::Null => None,
        value => Some(value.as_str()?.to_owned()),
    };
    Some(Family {
        handle: non_empty_of(row, "handle")?,
        current: row.get("current")?.as_bool()?,
        created_at: count_of(row, "createdAt")?,
        expires_at: count_of(row, "expiresAt")?,
        user_agent,
        audiences: strings_of(row, "audiences")?,
    })
}

fn security_of(data: &Value) -> Option<Security> {
    let rows = data.get("families")?.as_array()?;
    let mut families = Vec::with_capacity(rows.len());
    for row in rows {
        families.push(family_of(row)?);
    }
    for (index, family) in families.iter().enumerate() {
        if families[..index]
            .iter()
            .any(|seen| seen.handle == family.handle)
        {
            return None;
        }
    }
    let mfa_fresh_until = match data.get("mfaFreshUntil")? {
        Value::Null => None,
        _ => Some(count_of(data, "mfaFreshUntil")?),
    };
    Some(Security {
        account_key: non_empty_of(data, "accountKey")?,
        revision: non_empty_of(data, "revision")?,
        mfa_enabled: data.get("mfaEnabled")?.as_bool()?,
        mfa_fresh_until,
        families,
        legacy_sessions: count_of(data, "legacySessions")?,
    })
}

fn invitation_of(data: &Value) -> Option<Invitation> {
    Some(Invitation {
        name: text_of(data, "name")?,
        email: non_empty_of(data, "email")?,
        existing_account: data.get("existingAccount")?.as_bool()?,
    })
}

fn invitation_list_item_of(row: &Value) -> Option<InvitationListItem> {
    let delivery_state = match row.get("delivery_state")? {
        Value::Null => None,
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        _ => return None,
    };
    let attempts = match row.get("attempts")? {
        Value::Null => None,
        _ => Some(count_of(row, "attempts")?),
    };
    let error = match row.get("error")? {
        Value::Null => None,
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        _ => return None,
    };
    let sent_at = match row.get("sent_at")? {
        Value::Null => None,
        _ => Some(count_of(row, "sent_at")?),
    };
    Some(InvitationListItem {
        id: non_empty_of(row, "id")?,
        person_id: non_empty_of(row, "person_id")?,
        email: non_empty_of(row, "email")?,
        status: non_empty_of(row, "status")?,
        expires_at: count_of(row, "expires_at")?,
        delivery_state,
        attempts,
        error,
        sent_at,
    })
}

fn invitation_list_of(root: &Value) -> Option<Vec<InvitationListItem>> {
    let rows = root.get("invitations")?.as_array()?;
    if rows.len() > 100 {
        return None;
    }
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(invitation_list_item_of(row)?);
    }
    for (index, item) in items.iter().enumerate() {
        if items[..index].iter().any(|seen| seen.id == item.id) {
            return None;
        }
    }
    Some(items)
}

fn known_keys(row: &Value, keys: &[&str]) -> bool {
    let Some(map) = row.as_object() else {
        return false;
    };
    map.keys().all(|key| keys.contains(&key.as_str()))
}

fn opt_non_empty_of(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key)? {
        Value::Null => Some(None),
        Value::String(value) if !value.is_empty() => Some(Some(value.clone())),
        _ => None,
    }
}

pub fn work_from_ok(value: &str) -> bool {
    if !(1..=2000).contains(&value.encode_utf16().count())
        || value.chars().any(|character| character <= ' ')
    {
        return false;
    }
    let rest = value
        .strip_prefix("/holdings/")
        .or_else(|| value.strip_prefix("/platform/"));
    let Some(rest) = rest else {
        return false;
    };
    if rest.is_empty() || rest.starts_with('/') {
        return false;
    }
    let path = value.split(['?', '#']).next().unwrap_or(value);
    if path.contains('\\') {
        return false;
    }
    let bytes = path.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return false;
            }
            let Ok(byte) =
                u8::from_str_radix(std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or(""), 16)
            else {
                return false;
            };
            if byte == 0x2f || byte == 0x5c || byte <= 0x1f {
                return false;
            }
            index += 3;
        } else {
            index += 1;
        }
    }
    true
}

fn checked_work_context_query(query: &WorkContextQuery) -> Result<(), AccountError> {
    let invalid = || AccountError::Invalid("Use the current workspace page.".into());
    if !work_from_ok(&query.from) {
        return Err(invalid());
    }
    if let Some(company_id) = &query.company_id {
        if !(1..=128).contains(&company_id.encode_utf16().count()) {
            return Err(invalid());
        }
    }
    Ok(())
}

fn work_current_of(row: &Value) -> Option<WorkCurrent> {
    match text_of(row, "kind")?.as_str() {
        "platform" if exact_keys(row, &["kind"]) => Some(WorkCurrent::Platform),
        "holding" if exact_keys(row, &["kind", "holdingSlug", "companyId"]) => {
            Some(WorkCurrent::Holding {
                holding_slug: non_empty_of(row, "holdingSlug")?,
                company_id: non_empty_of(row, "companyId")?,
            })
        }
        "branch" if exact_keys(row, &["kind", "holdingSlug", "companyId", "branchId"]) => {
            Some(WorkCurrent::Branch {
                holding_slug: non_empty_of(row, "holdingSlug")?,
                company_id: non_empty_of(row, "companyId")?,
                branch_id: non_empty_of(row, "branchId")?,
            })
        }
        "department"
            if exact_keys(
                row,
                &[
                    "kind",
                    "holdingSlug",
                    "companyId",
                    "branchId",
                    "departmentId",
                ],
            ) =>
        {
            Some(WorkCurrent::Department {
                holding_slug: non_empty_of(row, "holdingSlug")?,
                company_id: non_empty_of(row, "companyId")?,
                branch_id: opt_non_empty_of(row, "branchId")?,
                department_id: non_empty_of(row, "departmentId")?,
            })
        }
        _ => None,
    }
}

fn work_problem_of(row: &Value) -> Option<WorkProblem> {
    if !exact_keys(row, &["code", "message"]) {
        return None;
    }
    Some(WorkProblem {
        code: non_empty_of(row, "code")?,
        message: non_empty_of(row, "message")?,
    })
}

fn work_context_ref_of(row: &Value) -> Option<WorkContextRef> {
    if !exact_keys(row, &["userId", "companyId", "assignmentId", "revision"]) {
        return None;
    }
    Some(WorkContextRef {
        user_id: non_empty_of(row, "userId")?,
        company_id: non_empty_of(row, "companyId")?,
        assignment_id: non_empty_of(row, "assignmentId")?,
        revision: count_of(row, "revision")?,
    })
}

fn work_assignment_of(row: &Value) -> Option<WorkAssignment> {
    if !known_keys(
        row,
        &[
            "id",
            "version",
            "label",
            "validUntil",
            "role",
            "companyId",
            "branchId",
            "modules",
            "scopeKind",
            "scopeNodeId",
        ],
    ) {
        return None;
    }
    if let Some(branch_id) = row.get("branchId") {
        match branch_id {
            Value::Null => {}
            Value::String(value) if !value.is_empty() => {}
            _ => return None,
        }
    }
    if let Some(version) = row.get("version") {
        let valid = version
            .as_i64()
            .is_some_and(|number| (1..=9_007_199_254_740_991).contains(&number));
        if !valid {
            return None;
        }
    }
    if row.get("label").is_some_and(|label| label.as_str().is_none()) {
        return None;
    }
    if let Some(valid_until) = row.get("validUntil") {
        let valid = valid_until
            .as_i64()
            .is_some_and(|number| (0..=9_007_199_254_740_991).contains(&number));
        if !valid {
            return None;
        }
    }
    if row.get("modules").is_some() && strings_of(row, "modules").is_none() {
        return None;
    }
    Some(WorkAssignment {
        id: non_empty_of(row, "id")?,
        role: non_empty_of(row, "role")?,
        scope_kind: non_empty_of(row, "scopeKind")?,
        company_id: opt_non_empty_of(row, "companyId")?,
        scope_node_id: opt_non_empty_of(row, "scopeNodeId")?,
    })
}

fn work_brand_ok(row: &Value) -> bool {
    known_keys(row, &["label", "initials", "primaryUrl"])
        && non_empty_of(row, "label").is_some()
        && non_empty_of(row, "initials").is_some()
        && row
            .get("primaryUrl")
            .is_none_or(|value| value.as_str().is_some_and(|url| !url.is_empty()))
}

fn work_department_of(row: &Value) -> Option<WorkChoiceDepartment> {
    if !exact_keys(row, &["kind", "id", "label", "destination"])
        || text_of(row, "kind")? != "department"
    {
        return None;
    }
    Some(WorkChoiceDepartment {
        id: non_empty_of(row, "id")?,
        label: non_empty_of(row, "label")?,
        destination: non_empty_of(row, "destination")?,
    })
}

fn opt_destination_of(row: &Value) -> Option<Option<String>> {
    match row.get("destination") {
        None => Some(None),
        Some(Value::String(value)) if !value.is_empty() => Some(Some(value.clone())),
        Some(_) => None,
    }
}

fn work_departments_of(row: &Value) -> Option<Vec<WorkChoiceDepartment>> {
    let rows = row.get("departments")?.as_array()?;
    if rows.len() > 512 {
        return None;
    }
    rows.iter().map(work_department_of).collect()
}

fn work_branch_of(row: &Value) -> Option<WorkChoiceBranch> {
    if !known_keys(
        row,
        &["kind", "id", "label", "destination", "departments", "brand"],
    ) || text_of(row, "kind")? != "branch"
    {
        return None;
    }
    if let Some(brand) = row.get("brand") {
        if !work_brand_ok(brand) {
            return None;
        }
    }
    Some(WorkChoiceBranch {
        id: non_empty_of(row, "id")?,
        label: non_empty_of(row, "label")?,
        destination: opt_destination_of(row)?,
        departments: work_departments_of(row)?,
    })
}

fn work_company_of(row: &Value) -> Option<WorkChoiceCompany> {
    if !known_keys(
        row,
        &[
            "id",
            "label",
            "destination",
            "switchEndpoint",
            "branches",
            "departments",
        ],
    ) {
        return None;
    }
    if let Some(endpoint) = row.get("switchEndpoint") {
        if !endpoint.as_str().is_some_and(|value| !value.is_empty()) {
            return None;
        }
    }
    let branch_rows = row.get("branches")?.as_array()?;
    if branch_rows.len() > 512 {
        return None;
    }
    let branches = branch_rows.iter().map(work_branch_of).collect::<Option<Vec<_>>>()?;
    Some(WorkChoiceCompany {
        id: non_empty_of(row, "id")?,
        label: non_empty_of(row, "label")?,
        destination: opt_destination_of(row)?,
        branches,
        departments: work_departments_of(row)?,
    })
}

fn work_choice_of(row: &Value) -> Option<WorkChoice> {
    match text_of(row, "kind")?.as_str() {
        "platform" if exact_keys(row, &["kind", "label", "destination"]) => {
            Some(WorkChoice::Platform {
                label: non_empty_of(row, "label")?,
                destination: non_empty_of(row, "destination")?,
            })
        }
        "holding"
            if known_keys(row, &["kind", "holdingSlug", "label", "companies", "brand"]) =>
        {
            if let Some(brand) = row.get("brand") {
                if !work_brand_ok(brand) {
                    return None;
                }
            }
            let company_rows = row.get("companies")?.as_array()?;
            if company_rows.len() > 100 {
                return None;
            }
            let companies = company_rows
                .iter()
                .map(work_company_of)
                .collect::<Option<Vec<_>>>()?;
            Some(WorkChoice::Holding {
                holding_slug: non_empty_of(row, "holdingSlug")?,
                label: non_empty_of(row, "label")?,
                companies,
            })
        }
        _ => None,
    }
}

fn work_context_of(data: &Value) -> Option<WorkContext> {
    let user_row = data.get("user")?;
    if !exact_keys(user_row, &["id", "name", "email"]) {
        return None;
    }
    let user = WorkContextUser {
        id: non_empty_of(user_row, "id")?,
        name: non_empty_of(user_row, "name")?,
        email: non_empty_of(user_row, "email")?,
    };
    let status = text_of(data, "status")?;
    if !matches!(
        status.as_str(),
        "ready" | "role-required" | "workspace-required" | "forbidden"
    ) {
        return None;
    }
    let current = match data.get("current") {
        None => None,
        Some(row) => Some(work_current_of(row)?),
    };
    let problem = match data.get("problem") {
        None => None,
        Some(row) => Some(work_problem_of(row)?),
    };
    let context = match data.get("context")? {
        Value::Null => None,
        row => Some(work_context_ref_of(row)?),
    };
    let assignment_rows = data.get("assignments")?.as_array()?;
    if assignment_rows.len() > 512 {
        return None;
    }
    let mut assignments = Vec::with_capacity(assignment_rows.len());
    for row in assignment_rows {
        assignments.push(work_assignment_of(row)?);
    }
    for (index, item) in assignments.iter().enumerate() {
        if assignments[..index].iter().any(|seen| seen.id == item.id) {
            return None;
        }
    }
    let choice_rows = data.get("choices")?.as_array()?;
    if choice_rows.len() > 100 {
        return None;
    }
    let choices = choice_rows
        .iter()
        .map(work_choice_of)
        .collect::<Option<Vec<_>>>()?;
    let parsed = WorkContext {
        user,
        from: non_empty_of(data, "from")?,
        status,
        same_workspace: data.get("sameWorkspace")?.as_bool()?,
        can_use_workspace: data.get("canUseWorkspace")?.as_bool()?,
        requires_workspace_selection: data.get("requiresWorkspaceSelection")?.as_bool()?,
        current,
        can_manage_erpx: data.get("canManageErpx")?.as_bool()?,
        assignments,
        assignment_id: opt_non_empty_of(data, "assignmentId")?,
        revision: count_of(data, "revision")?,
        context,
        problem,
        choices,
    };
    if let Some(reference) = &parsed.context {
        if reference.user_id != parsed.user.id
            || parsed.assignment_id.as_deref() != Some(reference.assignment_id.as_str())
        {
            return None;
        }
    }
    if parsed.status == "ready" {
        let ready = parsed.can_use_workspace
            && parsed.same_workspace
            && !parsed.requires_workspace_selection
            && parsed.context.is_some()
            && parsed.problem.is_none()
            && parsed.assignment_id.is_some();
        if !ready {
            return None;
        }
    } else {
        if parsed.can_use_workspace
            || parsed.same_workspace
            || parsed.context.is_some()
            || parsed.problem.is_none()
        {
            return None;
        }
        if parsed.status == "role-required" {
            if parsed.requires_workspace_selection {
                return None;
            }
        } else if parsed.requires_workspace_selection
            != (!parsed.choices.is_empty() || parsed.can_manage_erpx)
        {
            return None;
        }
    }
    Some(parsed)
}

fn checked_role_selection(input: &RoleSelection) -> Result<(), AccountError> {
    let invalid = || AccountError::Invalid("Select a current assigned role.".into());
    let text_ok = |value: &str, max: usize| (1..=max).contains(&value.encode_utf16().count());
    let version_ok = match &input.version {
        RoleVersion::Number(number) => (1..=9_007_199_254_740_991).contains(number),
        RoleVersion::Text(text) => opaque_handle(text),
    };
    let key_ok = (8..=128).contains(&input.key.chars().count())
        && input
            .key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-'));
    if !text_ok(&input.workspace_key, 4096)
        || !text_ok(&input.assignment_id, 128)
        || !text_ok(&input.account_key, 128)
        || !(0..=9_007_199_254_740_991).contains(&input.revision)
        || !version_ok
        || !key_ok
    {
        return Err(invalid());
    }
    Ok(())
}

pub fn quick_from_ok(area: QuickArea, from: Option<&str>) -> bool {
    if area != QuickArea::WorkRole {
        return true;
    }
    let Some(value) = from else {
        return false;
    };
    if value.is_empty()
        || value.encode_utf16().count() > 2000
        || value.chars().any(|character| character <= ' ')
    {
        return false;
    }
    let path = value.split(['?', '#']).next().unwrap_or(value);
    let Some(rest) = path.strip_prefix("/holdings/") else {
        return false;
    };
    if path.contains('\\') || rest.is_empty() || rest.starts_with('/') {
        return false;
    }
    let bytes = path.as_bytes();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if bytes[index] == b'%' {
            let hex = &bytes[index + 1..index + 3];
            if hex.iter().all(|byte| byte.is_ascii_hexdigit()) {
                let lower = hex.to_ascii_lowercase();
                if lower == [b'2', b'f']
                    || lower == [b'5', b'c']
                    || (lower[0] == b'0' || lower[0] == b'1')
                {
                    return false;
                }
                index += 3;
                continue;
            }
        }
        index += 1;
    }
    true
}

fn quick_suffix(area: QuickArea, from: Option<&str>) -> Result<String, AccountError> {
    let base = format!("/api/v1/account/quick-access/{}", area.wire());
    if area != QuickArea::WorkRole {
        return Ok(base);
    }
    if !quick_from_ok(area, from) {
        return Err(AccountError::Invalid(
            "Select a current workspace to save your shortcuts.".into(),
        ));
    }
    Ok(format!("{base}?from={}", escape(from.unwrap_or_default())))
}

fn checked_quick_save(input: &QuickSave) -> Result<(), AccountError> {
    let invalid = || AccountError::Invalid("Review your selected shortcuts.".into());
    let version_ok = (0..=9_007_199_254_740_991).contains(&input.expected_version);
    let pins_ok = match &input.pinned_ids {
        None => true,
        Some(pins) => {
            if pins.len() > 6 {
                false
            } else {
                let mut seen: Vec<&String> = Vec::with_capacity(pins.len());
                let mut ok = true;
                for pin in pins {
                    let length = pin.encode_utf16().count();
                    if length == 0 || length > 200 || seen.contains(&pin) {
                        ok = false;
                        break;
                    }
                    seen.push(pin);
                }
                ok
            }
        }
    };
    if !version_ok || !pins_ok || !erpx_client::wire::valid_command_key(&input.key) {
        return Err(invalid());
    }
    Ok(())
}

fn valid_time_user(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn valid_zone(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > 80 {
        return false;
    }
    let chars_ok = value.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'-' | b'+' | b'.')
    });
    (value == "UTC" || value.contains('/')) && chars_ok
}

fn time_pair_ok(mode: &str, time_zone: Option<&str>) -> bool {
    match mode {
        "system" => time_zone.is_none(),
        "manual" => time_zone.is_some_and(valid_zone),
        _ => false,
    }
}

fn checked_time_save(input: &TimePreferenceSave) -> Result<(), AccountError> {
    let invalid = || AccountError::Invalid("Review your time settings.".into());
    let version_ok = (0..=9_007_199_254_740_991).contains(&input.expected_version);
    let mode_ok = matches!(input.mode.as_str(), "system" | "manual");
    let hour_ok = matches!(input.hour_cycle.as_str(), "h12" | "h23");
    if !valid_time_user(&input.user_id)
        || !mode_ok
        || !hour_ok
        || !time_pair_ok(&input.mode, input.time_zone.as_deref())
        || !version_ok
        || !erpx_client::wire::valid_command_key(&input.key)
    {
        return Err(invalid());
    }
    Ok(())
}

fn time_preference_of(root: &Value) -> Option<TimePreference> {
    if !exact_keys(root, &["preference"]) {
        return None;
    }
    let preference = root.get("preference")?;
    if !exact_keys(preference, &["mode", "timeZone", "hourCycle", "version"]) {
        return None;
    }
    let mode = text_of(preference, "mode")?;
    if !matches!(mode.as_str(), "system" | "manual") {
        return None;
    }
    let hour_cycle = text_of(preference, "hourCycle")?;
    if !matches!(hour_cycle.as_str(), "h12" | "h23") {
        return None;
    }
    let version = count_of(preference, "version")?;
    let time_zone = match preference.get("timeZone")? {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        _ => return None,
    };
    if !time_pair_ok(&mode, time_zone.as_deref()) {
        return None;
    }
    Some(TimePreference {
        mode,
        time_zone,
        hour_cycle,
        version,
    })
}

fn origin_of(base: &str) -> Option<String> {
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

fn quick_of(data: &Value) -> Option<QuickAccess> {
    let map = data.as_object()?;
    if map.len() != 2 || !map.contains_key("pinnedIds") || !map.contains_key("version") {
        return None;
    }
    let version = count_of(data, "version")?;
    let pinned_ids = match data.get("pinnedIds")? {
        Value::Null => None,
        Value::Array(rows) => {
            if rows.len() > 6 {
                return None;
            }
            let mut out: Vec<String> = Vec::with_capacity(rows.len());
            for row in rows {
                let pin = row.as_str()?;
                let length = pin.encode_utf16().count();
                if length == 0 || length > 200 || out.iter().any(|seen| seen == pin) {
                    return None;
                }
                out.push(pin.to_owned());
            }
            Some(out)
        }
        _ => return None,
    };
    Some(QuickAccess {
        pinned_ids,
        version,
    })
}

fn version_of(value: &Value) -> Option<RoleVersion> {
    if let Some(number) = value.as_i64().filter(|_| value.is_i64() || value.is_u64()) {
        return (1..=9_007_199_254_740_991)
            .contains(&number)
            .then_some(RoleVersion::Number(number));
    }
    let text = value.as_str()?;
    opaque_handle(text).then(|| RoleVersion::Text(text.to_owned()))
}

fn user_of(row: &Value) -> Option<SwitcherUser> {
    Some(SwitcherUser {
        id: non_empty_of(row, "id")?,
        name: non_empty_of(row, "name")?,
        email: non_empty_of(row, "email")?,
    })
}

fn workspace_of(row: &Value) -> Option<SwitcherWorkspace> {
    row.get("scope")?.as_object()?;
    let branch = match row.get("branch")? {
        Value::Null => None,
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        _ => return None,
    };
    Some(SwitcherWorkspace {
        key: non_empty_of(row, "key")?,
        label: non_empty_of(row, "label")?,
        kind: non_empty_of(row, "kind")?,
        holding: non_empty_of(row, "holding")?,
        company: non_empty_of(row, "company")?,
        workspace: non_empty_of(row, "workspace")?,
        branch,
        product_id: non_empty_of(row, "productId")?,
        company_id: non_empty_of(row, "companyId")?,
        target: non_empty_of(row, "target")?,
    })
}

fn role_of(row: &Value) -> Option<SwitcherRole> {
    Some(SwitcherRole {
        id: non_empty_of(row, "id")?,
        label: non_empty_of(row, "label")?,
        version: version_of(row.get("version")?)?,
        selected: row.get("selected")?.as_bool()?,
    })
}

fn provider_of(row: &Value) -> Option<ProviderContext> {
    let choices_raw = row.get("choices")?.as_array()?;
    let mut choices = Vec::with_capacity(choices_raw.len());
    for choice in choices_raw {
        choices.push(ProviderChoice {
            id: non_empty_of(choice, "id")?,
            label: non_empty_of(choice, "label")?,
            version: non_empty_of(choice, "version")?,
        });
    }
    for (index, choice) in choices.iter().enumerate() {
        if choices[..index].iter().any(|seen| seen.id == choice.id) {
            return None;
        }
    }
    Some(ProviderContext {
        account_key: non_empty_of(row, "accountKey")?,
        context_key: non_empty_of(row, "contextKey")?,
        selected_id: non_empty_of(row, "selectedId")?,
        revision: count_of(row, "revision")?,
        choices,
    })
}

fn switcher_of(data: &Value) -> Option<SwitcherContext> {
    let user = user_of(data.get("user")?)?;
    let workspace_rows = data.get("workspaces")?.as_array()?;
    let mut workspaces = Vec::with_capacity(workspace_rows.len());
    for row in workspace_rows {
        workspaces.push(workspace_of(row)?);
    }
    for (index, workspace) in workspaces.iter().enumerate() {
        if workspaces[..index]
            .iter()
            .any(|seen| seen.key == workspace.key)
        {
            return None;
        }
    }
    let workspace = match data.get("workspace")? {
        Value::Null => None,
        _ => Some(workspace_of(data.get("workspace")?)?),
    };
    let role_rows = data.get("roles")?.as_array()?;
    let mut roles = Vec::with_capacity(role_rows.len());
    for row in role_rows {
        roles.push(role_of(row)?);
    }
    for (index, role) in roles.iter().enumerate() {
        if roles[..index].iter().any(|seen| seen.id == role.id) {
            return None;
        }
    }
    let provider = match data.get("provider")? {
        Value::Null => None,
        _ => Some(provider_of(data.get("provider")?)?),
    };
    Some(SwitcherContext {
        user,
        workspaces,
        workspace,
        roles,
        revision: count_of(data, "revision")?,
        provider,
    })
}

fn decision_of(row: &Value, assignment_id: &str) -> Option<Decision> {
    let permission = non_empty_of(row, "permission")?;
    if !valid_assignment_id(&permission) {
        return None;
    }
    let result = non_empty_of(row, "result")?;
    if !matches!(
        result.as_str(),
        "allowed" | "denied" | "conditional" | "unavailable"
    ) {
        return None;
    }
    if non_empty_of(row, "assignmentId").as_deref() != Some(assignment_id) {
        return None;
    }
    Some(Decision {
        permission,
        result,
        reasons: strings_of(row, "reasons")?,
        conditions: strings_of(row, "conditions")?,
    })
}

fn assignment_of(row: &Value) -> Option<Assignment> {
    let id = non_empty_of(row, "id")?;
    if !valid_assignment_id(&id) {
        return None;
    }
    let rows = row.get("decisions")?.as_array()?;
    let mut decisions = Vec::with_capacity(rows.len());
    for decision in rows {
        decisions.push(decision_of(decision, &id)?);
    }
    for (index, decision) in decisions.iter().enumerate() {
        if decisions[..index]
            .iter()
            .any(|seen| seen.permission == decision.permission)
        {
            return None;
        }
    }
    let holding_id = match row.get("holdingId") {
        None => None,
        Some(_) => opt_non_empty_of(row, "holdingId")?,
    };
    if holding_id
        .as_deref()
        .is_some_and(|value| !valid_assignment_id(value))
    {
        return None;
    }
    let company_id = match row.get("companyId") {
        None => None,
        Some(_) => opt_non_empty_of(row, "companyId")?,
    };
    if company_id
        .as_deref()
        .is_some_and(|value| !valid_assignment_id(value))
    {
        return None;
    }
    Some(Assignment {
        id,
        company: non_empty_of(row, "company")?,
        role: non_empty_of(row, "role")?,
        scope: non_empty_of(row, "scope")?,
        expires_at: count_of(row, "expiresAt")?,
        active: row.get("active")?.as_bool()?,
        identity: non_empty_of(row, "identity")?,
        decisions,
        holding_id,
        company_id,
    })
}

fn assignments_of(data: &Value) -> Option<Vec<Assignment>> {
    let rows = data.get("assignments")?.as_array()?;
    let mut assignments = Vec::with_capacity(rows.len());
    for row in rows {
        assignments.push(assignment_of(row)?);
    }
    for (index, assignment) in assignments.iter().enumerate() {
        if assignments[..index]
            .iter()
            .any(|seen| seen.id == assignment.id)
        {
            return None;
        }
    }
    Some(assignments)
}

fn valid_onboarding_name(value: &str) -> Option<String> {
    let trimmed = trim_reason(value);
    let length = trimmed.chars().count();
    if !(2..=100).contains(&length)
        || trimmed.chars().any(char::is_control)
        || value.chars().count() > 4096
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn valid_onboarding_slug(value: &str) -> bool {
    let bytes = value.as_bytes();
    (3..=40).contains(&bytes.len())
        && bytes.first().is_some_and(|byte| byte.is_ascii_lowercase())
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

fn valid_onboarding_slot_slug(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes.first().is_some_and(|byte| byte.is_ascii_lowercase())
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

fn valid_onboarding_slot_name(value: &str) -> bool {
    let trimmed = trim_reason(value);
    !trimmed.is_empty()
        && trimmed.chars().count() <= 200
        && value.chars().count() <= 4096
        && !value.chars().any(char::is_control)
}

fn checked_onboarding(input: &OnboardingInput) -> Result<(String, String), AccountError> {
    let invalid = || {
        AccountError::Invalid("Provide a company name, branch name and company URL.".into())
    };
    if !valid_onboarding_slug(&input.slug) {
        return Err(invalid());
    }
    let company_name = valid_onboarding_name(&input.company_name).ok_or_else(invalid)?;
    let branch_name = valid_onboarding_name(&input.branch_name).ok_or_else(invalid)?;
    Ok((company_name, branch_name))
}

fn onboarding_slot_of(row: &Value) -> Option<OnboardingSlot> {
    if !exact_keys(row, &["slug", "company_name", "branch_name", "state"]) {
        return None;
    }
    let slug = text_of(row, "slug")?;
    let company_name = text_of(row, "company_name")?;
    let branch_name = text_of(row, "branch_name")?;
    let state = text_of(row, "state")?;
    if !valid_onboarding_slot_slug(&slug)
        || !valid_onboarding_slot_name(&company_name)
        || !valid_onboarding_slot_name(&branch_name)
        || !matches!(state.as_str(), "available" | "provisioning" | "active")
    {
        return None;
    }
    Some(OnboardingSlot {
        state,
        slug,
        company_name,
        branch_name,
    })
}

fn onboarding_view_of(data: &Value) -> Option<OnboardingView> {
    if !exact_keys(data, &["enabled", "slot"]) {
        return None;
    }
    let enabled = data.get("enabled")?.as_bool()?;
    let slot = match data.get("slot")? {
        Value::Null => None,
        row => Some(onboarding_slot_of(row)?),
    };
    Some(OnboardingView { enabled, slot })
}

fn onboarding_href_of(data: &Value, slug: &str) -> Option<Option<String>> {
    if !exact_keys(data, &["state", "href"]) {
        return None;
    }
    match text_of(data, "state")?.as_str() {
        "active" => {
            let href = text_of(data, "href")?;
            if href != format!("/holdings/{slug}/home") {
                return None;
            }
            Some(Some(href))
        }
        "waitlisted" => match data.get("href")? {
            Value::Null => Some(None),
            _ => None,
        },
        _ => None,
    }
}

fn selected_of(data: &Value) -> Option<RoleSelected> {
    let href = match data.get("href")? {
        Value::Null => None,
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        _ => return None,
    };
    Some(RoleSelected { href })
}

fn root_of(body: &str) -> Result<Value, AccountError> {
    serde_json::from_str(body).map_err(|error| AccountError::Unavailable(error.to_string()))
}

fn data_of(body: &str) -> Result<Value, AccountError> {
    data_envelope(body).map_err(AccountError::Unavailable)
}

impl<T: Transport + Send + Sync> AccountPort for HttpAccountPort<T> {
    fn get_profile<'a>(&'a self) -> Fut<'a, Profile> {
        Box::pin(async move { self.fetch_profile() })
    }

    fn save_profile<'a>(&'a self, input: &'a ProfileSave) -> Fut<'a, Profile> {
        Box::pin(async move { self.fetch_save_profile(input) })
    }

    fn get_security<'a>(&'a self) -> Fut<'a, Security> {
        Box::pin(async move { self.fetch_security() })
    }

    fn get_onboarding<'a>(&'a self) -> Fut<'a, OnboardingView> {
        Box::pin(async move { self.fetch_onboarding() })
    }

    fn submit_onboarding<'a>(&'a self, input: &'a OnboardingInput) -> Fut<'a, Option<String>> {
        Box::pin(async move { self.fetch_submit_onboarding(input) })
    }

    fn inspect_invitation<'a>(&'a self, token: &'a str) -> Fut<'a, Invitation> {
        Box::pin(async move { self.fetch_invitation(token) })
    }

    fn accept_invitation<'a>(
        &'a self,
        token: &'a str,
        password: &'a str,
        key: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move { self.fetch_accept(token, password, key) })
    }

    fn enroll_legal_invitation<'a>(
        &'a self,
        token: &'a str,
        name: &'a str,
        password: &'a str,
        key: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move { self.fetch_enroll_legal(token, name, password, key) })
    }

    fn revoke_security<'a>(&'a self, input: &'a RevokeInput) -> Fut<'a, Revoked> {
        Box::pin(async move { self.fetch_revoke(input) })
    }

    fn enroll_mfa<'a>(&'a self, input: &'a MfaEnrollInput) -> Fut<'a, MfaEnrollment> {
        Box::pin(async move { self.fetch_enroll_mfa(input) })
    }

    fn verify_mfa<'a>(&'a self, input: &'a MfaVerifyInput) -> Fut<'a, MfaVerified> {
        Box::pin(async move { self.fetch_verify_mfa(input) })
    }

    fn get_emergency<'a>(&'a self) -> Fut<'a, EmergencyStatus> {
        Box::pin(async move { self.fetch_emergency() })
    }

    fn activate_emergency<'a>(&'a self, input: &'a EmergencyInput) -> Fut<'a, EmergencyActivated> {
        Box::pin(async move { self.fetch_activate_emergency(input) })
    }

    fn revoke_emergency<'a>(&'a self, input: &'a EmergencyInput) -> Fut<'a, EmergencyRevoked> {
        Box::pin(async move { self.fetch_revoke_emergency(input) })
    }

    fn list_device_accounts<'a>(&'a self) -> Fut<'a, DeviceAccounts> {
        Box::pin(async move { self.fetch_list_devices() })
    }

    fn initialize_device_accounts<'a>(
        &'a self,
        input: &'a DeviceInitializeInput,
    ) -> Fut<'a, DeviceAccounts> {
        Box::pin(async move { self.fetch_initialize_devices(input) })
    }

    fn set_active_device<'a>(&'a self, input: &'a DeviceSelection) -> Fut<'a, DeviceAccounts> {
        Box::pin(async move { self.fetch_set_active_device(input) })
    }

    fn get_switcher_context<'a>(&'a self, workspace: Option<&'a str>) -> Fut<'a, SwitcherContext> {
        Box::pin(async move { self.fetch_switcher(workspace) })
    }

    fn select_role<'a>(&'a self, input: &'a RoleSelection) -> Fut<'a, RoleSelected> {
        Box::pin(async move { self.fetch_select_role(input) })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, Vec<Assignment>> {
        Box::pin(async move { self.fetch_assignments() })
    }

    fn list_access_reviews<'a>(&'a self) -> Fut<'a, AccessReviews> {
        Box::pin(async move { self.fetch_access_reviews() })
    }

    fn start_access_review<'a>(
        &'a self,
        input: &'a AccessReviewStartInput,
    ) -> Fut<'a, AccessReviewReceipt> {
        Box::pin(async move { self.fetch_start_access_review(input) })
    }

    fn decide_access_review_item<'a>(
        &'a self,
        input: &'a AccessReviewDecisionInput,
    ) -> Fut<'a, AccessReviewReceipt> {
        Box::pin(async move { self.fetch_decide_access_review_item(input) })
    }

    fn cancel_access_review<'a>(
        &'a self,
        input: &'a AccessReviewCancelInput,
    ) -> Fut<'a, AccessReviewReceipt> {
        Box::pin(async move { self.fetch_cancel_access_review(input) })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async move { self.fetch_assignment(id) })
    }

    fn list_invitations<'a>(
        &'a self,
        scope: &'a InvitationListScope,
    ) -> Fut<'a, Vec<InvitationListItem>> {
        Box::pin(async move { self.fetch_invitations(scope) })
    }

    fn grant_directory_access<'a>(
        &'a self,
        input: &'a DirectoryGrantInput,
        invite: bool,
    ) -> Fut<'a, AccessReceipt> {
        Box::pin(async move { self.fetch_grant_directory(input, invite) })
    }

    fn revoke_directory_assignment<'a>(
        &'a self,
        input: &'a DirectoryRevokeInput,
    ) -> Fut<'a, AccessReceipt> {
        Box::pin(async move { self.fetch_revoke_directory(input) })
    }

    fn invitation_action<'a>(
        &'a self,
        input: &'a InvitationActionInput,
    ) -> Fut<'a, AccessReceipt> {
        Box::pin(async move { self.fetch_invitation_action(input) })
    }

    fn revoke_company_access<'a>(
        &'a self,
        input: &'a CompanyRevokeInput,
    ) -> Fut<'a, AccessReceipt> {
        Box::pin(async move { self.fetch_revoke_company(input) })
    }

    fn get_work_context<'a>(&'a self, query: &'a WorkContextQuery) -> Fut<'a, WorkContext> {
        Box::pin(async move { self.fetch_work_context(query) })
    }

    fn get_quick_access<'a>(
        &'a self,
        area: QuickArea,
        from: Option<&'a str>,
    ) -> Fut<'a, QuickAccess> {
        Box::pin(async move { self.fetch_quick(area, from) })
    }

    fn save_quick_access<'a>(&'a self, input: &'a QuickSave) -> Fut<'a, QuickAccess> {
        Box::pin(async move { self.fetch_save_quick(input) })
    }

    fn get_time_preference<'a>(&'a self, user_id: &'a str) -> Fut<'a, TimePreference> {
        Box::pin(async move { self.fetch_time_preference(user_id) })
    }

    fn save_time_preference<'a>(
        &'a self,
        input: &'a TimePreferenceSave,
    ) -> Fut<'a, TimePreference> {
        Box::pin(async move { self.fetch_save_time_preference(input) })
    }

    fn list_sessions<'a>(&'a self) -> Fut<'a, Vec<ListedSession>> {
        Box::pin(async move { self.fetch_list_sessions() })
    }

    fn revoke_other_sessions<'a>(&'a self, input: &'a SessionRevoke) -> Fut<'a, SessionReceipt> {
        Box::pin(async move { self.fetch_revoke_sessions(input, false) })
    }

    fn revoke_all_sessions<'a>(&'a self, input: &'a SessionRevoke) -> Fut<'a, SessionReceipt> {
        Box::pin(async move { self.fetch_revoke_sessions(input, true) })
    }

    fn get_current_session<'a>(&'a self) -> Fut<'a, Option<SessionInfo>> {
        Box::pin(async move { self.fetch_current_session() })
    }

    fn sign_out<'a>(&'a self, input: &'a SessionRevoke) -> Fut<'a, SessionReceipt> {
        Box::pin(async move { self.fetch_sign_out(input) })
    }

    fn update_profile_image<'a>(
        &'a self,
        input: &'a ProfileImageUpdate,
    ) -> Fut<'a, SessionReceipt> {
        Box::pin(async move { self.fetch_update_profile_image(input) })
    }

    fn sign_in_email<'a>(&'a self, input: &'a SignInInput) -> Fut<'a, SignedUser> {
        Box::pin(async move { self.fetch_sign_in_email(input) })
    }

    fn sign_in_directory<'a>(
        &'a self,
        input: &'a DirectorySignInInput,
    ) -> Fut<'a, DirectoryReceipt> {
        Box::pin(async move { self.fetch_sign_in_directory(input) })
    }

    fn sign_in_device_account<'a>(
        &'a self,
        input: &'a SignInInput,
    ) -> Fut<'a, DeviceAccounts> {
        Box::pin(async move { self.fetch_sign_in_device(input) })
    }

    fn verify_email_token<'a>(&'a self, input: &'a VerifyEmailTokenInput) -> Fut<'a, SignedUser> {
        Box::pin(async move { self.fetch_verify_email_token(input) })
    }

    fn request_password_reset<'a>(&'a self, input: &'a PasswordResetRequest) -> Fut<'a, ()> {
        Box::pin(async move { self.fetch_request_reset(input) })
    }

    fn reset_password<'a>(&'a self, input: &'a PasswordResetInput) -> Fut<'a, ()> {
        Box::pin(async move { self.fetch_reset_password(input) })
    }

    fn request_verification<'a>(&'a self, input: &'a VerificationRequestInput) -> Fut<'a, ()> {
        Box::pin(async move { self.fetch_request_verification(input) })
    }

    fn join_company<'a>(&'a self, input: &'a JoinInput) -> Fut<'a, ()> {
        Box::pin(async move { self.fetch_join(input) })
    }

    fn sign_up<'a>(&'a self, input: &'a SignUpInput) -> Fut<'a, ()> {
        Box::pin(async move { self.fetch_sign_up(input) })
    }

    fn change_password<'a>(&'a self, input: &'a PasswordChangeInput) -> Fut<'a, ()> {
        Box::pin(async move { self.fetch_change_password(input) })
    }

    fn verify_password<'a>(&'a self, input: &'a VerifyPasswordInput) -> Fut<'a, SessionReceipt> {
        Box::pin(async move { self.fetch_verify_password(input) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_client::{Transport, TransportResponse};
    use std::future::Future;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    #[derive(Clone)]
    struct Call {
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: String,
    }

    #[derive(Clone)]
    struct Rec {
        log: Arc<Mutex<Vec<Call>>>,
        reply: Arc<Result<(u16, String), String>>,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new(Ok((status, body.to_owned()))),
            }
        }

        fn down(message: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new(Err(message.to_owned())),
            }
        }

        fn calls(&self) -> Vec<Call> {
            self.log.lock().expect("log lock").clone()
        }

        fn record(&self, method: &str, url: &str, headers: &[(String, String)], body: &str) {
            self.log.lock().expect("log lock").push(Call {
                method: method.to_owned(),
                url: url.to_owned(),
                headers: headers.to_vec(),
                body: body.to_owned(),
            });
        }

        fn reply(&self) -> Result<TransportResponse, String> {
            match self.reply.as_ref() {
                Ok((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.record("GET", url, headers, "");
            self.reply()
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.record("POST", url, headers, body);
            self.reply()
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.record("PATCH", url, headers, body);
            self.reply()
        }
    }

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

    fn port(rec: Rec) -> HttpAccountPort<Rec> {
        HttpAccountPort::new(
            "https://account.example.test",
            vec![
                ("cookie".to_owned(), "session=abc".to_owned()),
                ("x-erpx-context-company".to_owned(), "co-1".to_owned()),
            ],
            rec,
        )
    }

    fn key() -> String {
        "erpx-v1-0123456789abcdef0123456789abcdef".to_owned()
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn reset_request_posts_exact_route_body_and_headers() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let result = run(p.request_password_reset(&PasswordResetRequest {
            email: " Ada@Example.test ".to_owned(),
            key: key(),
        }));
        assert_eq!(result, Ok(()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/request-password-reset"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({"email": "ada@example.test", "redirectTo": "/reset-password"})
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(
            header(&calls[0].headers, "accept"),
            Some("application/json")
        );
        assert_eq!(header(&calls[0].headers, "x-erpx-context-company"), None);
    }

    #[test]
    fn stale_identity_headers_never_reach_wire_on_get_or_post() {
        let stale_names = [
            "x-erpx-context-company",
            "x-erpx-context-assignment",
            "x-erpx-context-revision",
            "x-erpx-context-assignment-version",
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
            "x-erpx-context-department",
            "x-erpx-context-branch",
            "x-erpx-context-holding",
            "x-erpx-context-user",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-requested-company",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-context-permissions",
            "x-erpx-context-record",
            "x-erpx-context-branch-id",
            "x-erpx-context-department-id",
            "x-erpx-context-session",
            "x-erpx-context-actor",
        ];
        let base_headers = || {
            let mut headers = vec![
                ("cookie".to_owned(), "session=abc".to_owned()),
                ("authorization".to_owned(), "Bearer keep".to_owned()),
                ("x-custom".to_owned(), "keep".to_owned()),
                ("X-ERPX-CONTEXT-ROLE".to_owned(), "stale-role".to_owned()),
                ("X-ERPX-CONTEXT-ACTOR".to_owned(), "stale-actor".to_owned()),
                (
                    "X-ERPX-CONTEXT-RECORD".to_owned(),
                    "stale-record-major".to_owned(),
                ),
                (
                    "X-ErPx-CoNtExT-ReCoRd".to_owned(),
                    "stale-record-mixed".to_owned(),
                ),
            ];
            headers.extend(
                stale_names
                    .iter()
                    .map(|name| (name.to_string(), "stale".to_owned())),
            );
            headers
        };
        let assert_clean = |headers: &[(String, String)]| {
            for name in stale_names {
                assert_eq!(
                    headers
                        .iter()
                        .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                        .count(),
                    0,
                    "{name}"
                );
            }
            assert_eq!(header(headers, "cookie"), Some("session=abc"));
            assert_eq!(header(headers, "authorization"), Some("Bearer keep"));
            assert_eq!(header(headers, "x-custom"), Some("keep"));
            assert_eq!(header(headers, "accept"), Some("application/json"));
        };
        let get_rec = Rec::new(
            200,
            r#"{"data":{"name":"Ada","email":"ada@example.test","preferences":{"language":"en","appearance":"dark","version":1}}}"#,
        );
        let get_port =
            HttpAccountPort::new("https://account.example.test", base_headers(), get_rec.clone());
        assert!(run(get_port.get_profile()).is_ok());
        let get_calls = get_rec.calls();
        assert_eq!(get_calls.len(), 1);
        assert_clean(&get_calls[0].headers);
        let post_rec = Rec::new(200, "{\"status\":true}");
        let post_port =
            HttpAccountPort::new("https://account.example.test", base_headers(), post_rec.clone());
        assert_eq!(
            run(post_port.request_password_reset(&PasswordResetRequest {
                email: "ada@example.test".to_owned(),
                key: key(),
            })),
            Ok(())
        );
        let post_calls = post_rec.calls();
        assert_eq!(post_calls.len(), 1);
        assert_clean(&post_calls[0].headers);
        assert_eq!(
            post_calls[0]
                .headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .count(),
            1
        );
        assert_eq!(
            post_calls[0]
                .headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                .count(),
            1
        );
    }

    #[test]
    fn stale_idempotency_key_never_reaches_wire_on_retry() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = HttpAccountPort::new(
            "https://account.example.test",
            vec![
                ("cookie".to_owned(), "session=abc".to_owned()),
                ("idempotency-key".to_owned(), "stale-key-0001".to_owned()),
                ("Idempotency-Key".to_owned(), "stale-key-0002".to_owned()),
                ("content-type".to_owned(), "text/plain".to_owned()),
            ],
            rec.clone(),
        );
        let input = PasswordResetRequest {
            email: "ada@example.test".to_owned(),
            key: key(),
        };
        assert_eq!(run(p.request_password_reset(&input)), Ok(()));
        assert_eq!(run(p.request_password_reset(&input)), Ok(()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        let keys: Vec<Vec<&str>> = calls
            .iter()
            .map(|call| {
                call.headers
                    .iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                    .map(|(_, value)| value.as_str())
                    .collect()
            })
            .collect();
        assert_eq!(keys, vec![vec![key().as_str()], vec![key().as_str()]]);
        for call in &calls {
            let types: Vec<&str> = call
                .headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                .map(|(_, value)| value.as_str())
                .collect();
            assert_eq!(types, ["application/json"]);
            assert_eq!(header(&call.headers, "cookie"), Some("session=abc"));
        }
        assert_eq!(calls[0].body, calls[1].body);
        assert_eq!(calls[0].url, calls[1].url);
    }

    #[test]
    fn reset_request_rejects_bad_email_and_key_without_transport() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let bad_email = run(p.request_password_reset(&PasswordResetRequest {
            email: "not-an-email".to_owned(),
            key: key(),
        }));
        assert_eq!(
            bad_email,
            Err(AccountError::Invalid(
                "Enter a valid email address.".to_owned()
            ))
        );
        let bad_key = run(p.request_password_reset(&PasswordResetRequest {
            email: "ada@example.test".to_owned(),
            key: "x".to_owned(),
        }));
        assert!(matches!(bad_key, Err(AccountError::Invalid(_))));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn verification_posts_callback_url_and_parses_status() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let result = run(p.request_verification(&VerificationRequestInput {
            email: "ada@example.test".to_owned(),
            key: key(),
        }));
        assert_eq!(result, Ok(()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/send-verification-email"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({"email": "ada@example.test", "callbackURL": "/onboarding"})
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
    }

    #[test]
    fn reset_password_posts_exact_body() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let result = run(p.reset_password(&PasswordResetInput {
            token: "a".repeat(64),
            new_password: "twelve-chars!x".to_owned(),
            key: key(),
        }));
        assert_eq!(result, Ok(()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/reset-password"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({"newPassword": "twelve-chars!x", "token": "a".repeat(64)})
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
    }

    #[test]
    fn reset_password_rejects_bad_token_and_password_without_transport() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let bad_token = run(p.reset_password(&PasswordResetInput {
            token: "zz".to_owned(),
            new_password: "twelve-chars!x".to_owned(),
            key: key(),
        }));
        assert_eq!(
            bad_token,
            Err(AccountError::Invalid(
                "This link expired, was replaced or was already used. Request a new link."
                    .to_owned()
            ))
        );
        let short = run(p.reset_password(&PasswordResetInput {
            token: "a".repeat(64),
            new_password: "short".to_owned(),
            key: key(),
        }));
        assert_eq!(
            short,
            Err(AccountError::Invalid(
                "Use at least 12 characters.".to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn credential_errors_preserve_denied_malformed_and_transport() {
        let denied = Rec::new(
            401,
            "{\"error\":{\"code\":\"ACCOUNT_PROOF_UNAVAILABLE\",\"message\":\"This link expired, was replaced or was already used. Request a new link.\"}}",
        );
        let p = port(denied);
        let result = run(p.reset_password(&PasswordResetInput {
            token: "a".repeat(64),
            new_password: "twelve-chars!x".to_owned(),
            key: key(),
        }));
        assert_eq!(result, Err(AccountError::Unauthorized));

        let forbidden = Rec::new(
            403,
            "{\"error\":{\"code\":\"INVALID_ORIGIN\",\"message\":\"Open Account from an approved origin.\"}}",
        );
        let p = port(forbidden);
        let result = run(p.request_password_reset(&PasswordResetRequest {
            email: "ada@example.test".to_owned(),
            key: key(),
        }));
        assert_eq!(result, Err(AccountError::Unauthorized));

        let false_status = Rec::new(200, "{\"status\":false}");
        let p = port(false_status);
        let result = run(p.request_verification(&VerificationRequestInput {
            email: "ada@example.test".to_owned(),
            key: key(),
        }));
        assert_eq!(
            result,
            Err(AccountError::Unavailable(
                "malformed verification request".to_owned()
            ))
        );

        let extra_key = Rec::new(200, "{\"status\":true,\"extra\":1}");
        let p = port(extra_key);
        let result = run(p.request_password_reset(&PasswordResetRequest {
            email: "ada@example.test".to_owned(),
            key: key(),
        }));
        assert_eq!(
            result,
            Err(AccountError::Unavailable(
                "malformed reset request".to_owned()
            ))
        );

        let down = Rec::down("connection refused");
        let p = port(down);
        let result = run(p.request_password_reset(&PasswordResetRequest {
            email: "ada@example.test".to_owned(),
            key: key(),
        }));
        assert_eq!(
            result,
            Err(AccountError::Unavailable("connection refused".to_owned()))
        );
    }

    #[test]
    fn join_posts_exact_body_and_parses_joined() {
        let rec = Rec::new(200, "{\"data\":{\"joined\":true}}");
        let p = port(rec.clone());
        let result = run(p.join_company(&JoinInput {
            holding: "acme".to_owned(),
            token: "b".repeat(64),
            key: key(),
        }));
        assert_eq!(result, Ok(()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(calls[0].url, "https://account.example.test/api/v1/join");
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({"holding": "acme", "token": "b".repeat(64)})
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
    }

    #[test]
    fn join_rejects_bad_inputs_without_transport() {
        let rec = Rec::new(200, "{\"data\":{\"joined\":true}}");
        let p = port(rec.clone());
        for input in [
            JoinInput {
                holding: "acme".to_owned(),
                token: "b".repeat(63),
                key: key(),
            },
            JoinInput {
                holding: String::new(),
                token: "b".repeat(64),
                key: key(),
            },
            JoinInput {
                holding: "h".repeat(51),
                token: "b".repeat(64),
                key: key(),
            },
        ] {
            let result = run(p.join_company(&input));
            assert_eq!(
                result,
                Err(AccountError::Invalid(
                    "Open the current invitation link.".to_owned()
                ))
            );
        }
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn join_preserves_conflict_denied_and_malformed() {
        let used = Rec::new(
            409,
            "{\"error\":{\"code\":\"INVITE_USED\",\"message\":\"Invitation already used.\"}}",
        );
        let p = port(used);
        let result = run(p.join_company(&JoinInput {
            holding: "acme".to_owned(),
            token: "b".repeat(64),
            key: key(),
        }));
        assert_eq!(
            result,
            Err(AccountError::Conflict(
                "Invitation already used.".to_owned()
            ))
        );

        let denied = Rec::new(
            401,
            "{\"error\":{\"code\":\"UNAUTHENTICATED\",\"message\":\"Sign in to continue.\"}}",
        );
        let p = port(denied);
        let result = run(p.join_company(&JoinInput {
            holding: "acme".to_owned(),
            token: "b".repeat(64),
            key: key(),
        }));
        assert_eq!(result, Err(AccountError::Unauthorized));

        let not_joined = Rec::new(200, "{\"data\":{\"joined\":false}}");
        let p = port(not_joined);
        let result = run(p.join_company(&JoinInput {
            holding: "acme".to_owned(),
            token: "b".repeat(64),
            key: key(),
        }));
        assert_eq!(
            result,
            Err(AccountError::Unavailable(
                "malformed join in Account response".to_owned()
            ))
        );
    }

    fn signup_input() -> SignUpInput {
        SignUpInput {
            name: " Ada Example ".to_owned(),
            email: " Ada@Example.test ".to_owned(),
            password: "correct horse battery".to_owned(),
            invitation_token: "a".repeat(64),
            key: key(),
        }
    }

    #[test]
    fn sign_up_posts_exact_route_body_and_headers() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let result = run(p.sign_up(&signup_input()));
        assert_eq!(result, Ok(()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/sign-up/email"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "name": "Ada Example",
                "email": "ada@example.test",
                "password": "correct horse battery",
                "callbackURL": "/onboarding",
                "invitationToken": "a".repeat(64),
            })
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(header(&calls[0].headers, "x-erpx-context-company"), None);
    }

    #[test]
    fn sign_up_rejects_bad_inputs_without_transport() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let mut bad_name = signup_input();
        bad_name.name = "n".repeat(101);
        assert!(matches!(
            run(p.sign_up(&bad_name)),
            Err(AccountError::Invalid(_))
        ));
        let mut bad_email = signup_input();
        bad_email.email = "not-an-email".to_owned();
        assert_eq!(
            run(p.sign_up(&bad_email)),
            Err(AccountError::Invalid(
                "Enter a valid email address.".to_owned()
            ))
        );
        let mut bad_token = signup_input();
        bad_token.invitation_token = "A".repeat(64);
        assert_eq!(
            run(p.sign_up(&bad_token)),
            Err(AccountError::Invalid(
                "Enter the invitation code from your invitation email.".to_owned()
            ))
        );
        let mut bad_key = signup_input();
        bad_key.key = "x".to_owned();
        assert!(matches!(
            run(p.sign_up(&bad_key)),
            Err(AccountError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn sign_up_malformed_status_is_unavailable() {
        let rec = Rec::new(200, "{\"status\":false}");
        let p = port(rec);
        assert_eq!(
            run(p.sign_up(&signup_input())),
            Err(AccountError::Unavailable(
                "malformed sign-up in Account response".to_owned()
            ))
        );
    }

    #[test]
    fn change_password_posts_exact_route_body_and_headers() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let result = run(p.change_password(&PasswordChangeInput {
            current_password: "old-password-1".to_owned(),
            new_password: "new-password-2".to_owned(),
            key: key(),
        }));
        assert_eq!(result, Ok(()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/change-password"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "currentPassword": "old-password-1",
                "newPassword": "new-password-2",
            })
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
    }

    #[test]
    fn change_password_rejects_bad_inputs_without_transport() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        assert_eq!(
            run(p.change_password(&PasswordChangeInput {
                current_password: String::new(),
                new_password: "new-password-2".to_owned(),
                key: key(),
            })),
            Err(AccountError::Invalid(
                "Enter your current password.".to_owned()
            ))
        );
        assert_eq!(
            run(p.change_password(&PasswordChangeInput {
                current_password: "old-password-1".to_owned(),
                new_password: "short".to_owned(),
                key: key(),
            })),
            Err(AccountError::Invalid(
                "Use at least 12 characters.".to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn change_password_preserves_denied_and_malformed() {
        let denied = Rec::new(
            401,
            "{\"error\":{\"code\":\"INVALID_EMAIL_OR_PASSWORD\",\"message\":\"Check your email, password or approved Directory sign-in.\"}}",
        );
        let p = port(denied);
        assert_eq!(
            run(p.change_password(&PasswordChangeInput {
                current_password: "wrong-password".to_owned(),
                new_password: "new-password-2".to_owned(),
                key: key(),
            })),
            Err(AccountError::Unauthorized)
        );
        let malformed = Rec::new(200, "{\"status\":false}");
        let p = port(malformed);
        assert_eq!(
            run(p.change_password(&PasswordChangeInput {
                current_password: "old-password-1".to_owned(),
                new_password: "new-password-2".to_owned(),
                key: key(),
            })),
            Err(AccountError::Unavailable(
                "malformed password change in Account response".to_owned()
            ))
        );
    }

    fn profile_save_input() -> ProfileSave {
        ProfileSave {
            account_key: "a".repeat(64),
            name: " Ada Lovelace ".to_owned(),
            expected_name: "Ada".to_owned(),
            language: "th".to_owned(),
            appearance: "dark".to_owned(),
            expected_version: 0,
            key: key(),
        }
    }

    const PROFILE_SAVED: &str = "{\"data\":{\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"preferences\":{\"language\":\"th\",\"appearance\":\"dark\",\"version\":1}}}";

    #[test]
    fn accept_posts_idempotency_key_and_origin_headers() {
        let rec = Rec::new(200, "{\"data\":{\"activated\":true}}");
        let p = port(rec.clone());
        let result = run(p.accept_invitation("tok&en", "correct horse battery", &key()));
        assert_eq!(result, Ok(()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/account-invitations"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({"token": "tok&en", "password": "correct horse battery"})
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
    }

    #[test]
    fn accept_rejects_bad_key_without_transport() {
        let rec = Rec::new(200, "{\"data\":{\"activated\":true}}");
        let p = port(rec.clone());
        let result = run(p.accept_invitation("tok", "correct horse battery", "x"));
        assert!(matches!(result, Err(AccountError::Invalid(_))));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn accept_same_key_reused_verbatim_on_retry() {
        let rec = Rec::new(200, "{\"data\":{\"activated\":true}}");
        let p = port(rec.clone());
        assert_eq!(
            run(p.accept_invitation("tok", "correct horse battery", &key())),
            Ok(())
        );
        assert_eq!(
            run(p.accept_invitation("tok", "correct horse battery", &key())),
            Ok(())
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        let first = header(&calls[0].headers, "idempotency-key").map(str::to_owned);
        let second = header(&calls[1].headers, "idempotency-key").map(str::to_owned);
        assert_eq!(first, Some(key()));
        assert_eq!(second, first);
    }

    #[test]
    fn enroll_legal_posts_token_name_password_with_key_and_origin() {
        let rec = Rec::new(200, "{\"data\":{\"enrolled\":true}}");
        let p = port(rec.clone());
        let result = run(p.enroll_legal_invitation(
            "tok&en",
            " Ada Lovelace ",
            "correct horse battery",
            &key(),
        ));
        assert_eq!(result, Ok(()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/legal-portal/enroll"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "token": "tok&en",
                "name": "Ada Lovelace",
                "password": "correct horse battery"
            })
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
    }

    #[test]
    fn enroll_legal_rejects_bad_input_without_transport() {
        let rec = Rec::new(200, "{\"data\":{\"enrolled\":true}}");
        let p = port(rec.clone());
        let long_password = "x".repeat(201);
        for (token, name, password) in [
            ("", "Ada", "correct horse battery"),
            ("tok", "  ", "correct horse battery"),
            ("tok", "Ada", "short"),
            ("tok", "Ada", long_password.as_str()),
        ] {
            let result = run(p.enroll_legal_invitation(token, name, password, &key()));
            assert!(
                matches!(result, Err(AccountError::Invalid(_))),
                "{token:?} {name:?} {password:?}"
            );
        }
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn enroll_legal_rejects_malformed_success() {
        let rec = Rec::new(200, "{\"data\":{\"enrolled\":false}}");
        let p = port(rec.clone());
        let result = run(p.enroll_legal_invitation(
            "tok",
            "Ada",
            "correct horse battery",
            &key(),
        ));
        assert!(matches!(result, Err(AccountError::Unavailable(_))));
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn invitation_mutations_reject_extra_or_mismatched_receipts() {
        for body in [
            "{\"data\":{\"activated\":true,\"extra\":true}}",
            "{\"data\":{\"activated\":true,\"enrolled\":false}}",
        ] {
            let p = port(Rec::new(200, body));
            assert_eq!(
                run(p.accept_invitation("tok", "correct horse battery", &key())),
                Err(AccountError::Unavailable(
                    "malformed activation in Account response".to_owned()
                ))
            );
        }
        let p = port(Rec::new(
            200,
            "{\"data\":{\"enrolled\":true,\"extra\":true}}",
        ));
        assert_eq!(
            run(p.enroll_legal_invitation(
                "tok",
                "Ada",
                "correct horse battery",
                &key()
            )),
            Err(AccountError::Unavailable(
                "malformed enrollment in Legal response".to_owned()
            ))
        );
    }

    #[test]
    fn save_profile_patches_with_idempotency_key_header() {
        let rec = Rec::new(200, PROFILE_SAVED);
        let p = port(rec.clone());
        let input = profile_save_input();
        let result = run(p.save_profile(&input));
        assert_eq!(
            result,
            Ok(Profile {
                name: "Ada Lovelace".to_owned(),
                email: "ada@example.test".to_owned(),
                language: "th".to_owned(),
                appearance: "dark".to_owned(),
                version: 1,
            })
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "PATCH");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/account/profile"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "accountKey": "a".repeat(64),
                "name": "Ada Lovelace",
                "expectedName": "Ada",
                "language": "th",
                "appearance": "dark",
                "expectedVersion": 0,
            })
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(
            header(&calls[0].headers, "content-type"),
            Some("application/json")
        );
    }

    #[test]
    fn save_profile_same_key_reused_verbatim_on_retry() {
        let rec = Rec::new(200, PROFILE_SAVED);
        let p = port(rec.clone());
        let input = profile_save_input();
        assert!(run(p.save_profile(&input)).is_ok());
        assert!(run(p.save_profile(&input)).is_ok());
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        let first = header(&calls[0].headers, "idempotency-key").map(str::to_owned);
        let second = header(&calls[1].headers, "idempotency-key").map(str::to_owned);
        assert_eq!(first, Some(input.key.clone()));
        assert_eq!(second, first);
    }

    #[test]
    fn save_profile_unconfirmed_ack_is_unknown_and_not_resubmitted() {
        let input = profile_save_input();
        for body in [
            "{\"data\":{\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"preferences\":{\"language\":\"th\",\"appearance\":\"dark\",\"version\":0}}}",
            "{\"data\":{\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"preferences\":{\"language\":\"th\",\"appearance\":\"dark\",\"version\":2}}}",
            "{\"data\":{\"name\":\"Grace Hopper\",\"email\":\"ada@example.test\",\"preferences\":{\"language\":\"th\",\"appearance\":\"dark\",\"version\":1}}}",
            "{\"data\":{\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"preferences\":{\"language\":\"en\",\"appearance\":\"dark\",\"version\":1}}}",
            "{\"data\":{\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"preferences\":{\"language\":\"th\",\"appearance\":\"light\",\"version\":1}}}",
        ] {
            let rec = Rec::new(200, body);
            let p = port(rec.clone());
            assert_eq!(
                run(p.save_profile(&input)),
                Err(AccountError::Unavailable(
                    "Saved account settings could not be confirmed. Reload and review the current settings before trying again.".to_owned()
                )),
                "{body}"
            );
            assert_eq!(rec.calls().len(), 1, "{body}");
        }
    }

    #[test]
    fn save_profile_rejects_bad_key_without_transport() {
        let rec = Rec::new(200, PROFILE_SAVED);
        let p = port(rec.clone());
        let mut input = profile_save_input();
        input.key = "x".to_owned();
        let result = run(p.save_profile(&input));
        assert_eq!(
            result,
            Err(AccountError::Invalid(
                "Review your name, language and theme.".to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
    }

    fn current_session_body() -> String {
        "{\"session\":{\"id\":\"session-1\",\"userId\":\"user-1\",\"expiresAt\":\"2026-12-19T08:00:00Z\",\"createdAt\":\"2026-12-18T08:00:00Z\",\"updatedAt\":\"2026-12-18T08:00:00Z\"},\"user\":{\"id\":\"user-1\",\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"emailVerified\":true,\"image\":null}}".to_owned()
    }

    fn sample_session_info() -> SessionInfo {
        SessionInfo {
            user_id: "user-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            email: "ada@example.test".to_owned(),
            email_verified: true,
            image: None,
            session_id: "session-1".to_owned(),
            expires_at: "2026-12-19T08:00:00Z".to_owned(),
            created_at: "2026-12-18T08:00:00Z".to_owned(),
            updated_at: "2026-12-18T08:00:00Z".to_owned(),
        }
    }

    #[test]
    fn current_session_reads_exact_route_and_parses_populated() {
        let rec = Rec::new(200, &current_session_body());
        let p = port(rec.clone());
        assert_eq!(run(p.get_current_session()), Ok(Some(sample_session_info())));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "GET");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/get-session"
        );
    }

    #[test]
    fn current_session_parses_null_when_signed_out() {
        let rec = Rec::new(200, "null");
        let p = port(rec.clone());
        assert_eq!(run(p.get_current_session()), Ok(None));
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn current_session_preserves_denied_and_transport() {
        let denied = port(Rec::new(
            401,
            "{\"error\":{\"code\":\"SIGN_IN_REQUIRED\",\"message\":\"Sign in.\"}}",
        ));
        assert_eq!(
            run(denied.get_current_session()),
            Err(AccountError::Unauthorized)
        );
        let down = port(Rec::down("connection refused"));
        assert_eq!(
            run(down.get_current_session()),
            Err(AccountError::Unavailable(
                "connection refused".to_owned()
            ))
        );
    }

    #[test]
    fn current_session_rejects_malformed_without_fabricating() {
        let mismatched = current_session_body().replace("\"userId\":\"user-1\"", "\"userId\":\"user-2\"");
        let bad_date = current_session_body().replace("2026-12-19T08:00:00Z", "2026-12-19");
        let missing_flag = current_session_body().replace("\"emailVerified\":true,", "");
        let extra_key = current_session_body().replace(
            "\"image\":null}}",
            "\"image\":null,\"token\":\"secret\"}}",
        );
        for body in [mismatched, bad_date, missing_flag, extra_key] {
            let p = port(Rec::new(200, &body));
            assert_eq!(
                run(p.get_current_session()),
                Err(AccountError::Unavailable(
                    "malformed current sign-in in Account response".to_owned()
                ))
            );
        }
    }

    #[test]
    fn sign_out_posts_exact_route_body_and_headers() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let input = SessionRevoke { key: key() };
        assert_eq!(
            run(p.sign_out(&input)),
            Ok(SessionReceipt { status: true })
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/sign-out"
        );
        assert_eq!(calls[0].body, "{}");
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
    }

    #[test]
    fn sign_out_same_key_reused_verbatim_on_retry() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let input = SessionRevoke { key: key() };
        assert!(run(p.sign_out(&input)).is_ok());
        assert!(run(p.sign_out(&input)).is_ok());
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        let first = header(&calls[0].headers, "idempotency-key").map(str::to_owned);
        let second = header(&calls[1].headers, "idempotency-key").map(str::to_owned);
        assert_eq!(first, Some(input.key.clone()));
        assert_eq!(second, first);
        assert_eq!(calls[0].body, calls[1].body);
    }

    #[test]
    fn sign_out_preserves_denied_and_malformed() {
        let input = SessionRevoke { key: key() };
        let denied = port(Rec::new(
            403,
            "{\"error\":{\"code\":\"INVALID_ORIGIN\",\"message\":\"Run this action from the current origin.\"}}",
        ));
        assert_eq!(run(denied.sign_out(&input)), Err(AccountError::Unauthorized));
        let malformed = port(Rec::new(200, "{\"status\":false}"));
        assert_eq!(
            run(malformed.sign_out(&input)),
            Err(AccountError::Unavailable(
                "malformed sign-out in Account response".to_owned()
            ))
        );
        let down = port(Rec::down("connection refused"));
        assert_eq!(
            run(down.sign_out(&input)),
            Err(AccountError::Unavailable(
                "connection refused".to_owned()
            ))
        );
    }

    #[test]
    fn sign_out_rejects_bad_key_without_transport() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let input = SessionRevoke {
            key: "x".to_owned(),
        };
        assert_eq!(
            run(p.sign_out(&input)),
            Err(AccountError::Invalid(
                "Review your sign-in request.".to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn profile_image_posts_exact_route_body_and_headers() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let input = ProfileImageUpdate {
            image: Some("https://example.test/ada.png".to_owned()),
            key: key(),
        };
        assert_eq!(
            run(p.update_profile_image(&input)),
            Ok(SessionReceipt { status: true })
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/update-user"
        );
        assert_eq!(calls[0].body, "{\"image\":\"https://example.test/ada.png\"}");
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
    }

    #[test]
    fn profile_image_remove_sends_null_and_reuses_key_on_retry() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let input = ProfileImageUpdate {
            image: None,
            key: key(),
        };
        assert!(run(p.update_profile_image(&input)).is_ok());
        assert!(run(p.update_profile_image(&input)).is_ok());
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].body, "{\"image\":null}");
        assert_eq!(calls[1].body, calls[0].body);
        let first = header(&calls[0].headers, "idempotency-key").map(str::to_owned);
        let second = header(&calls[1].headers, "idempotency-key").map(str::to_owned);
        assert_eq!(first, Some(input.key.clone()));
        assert_eq!(second, first);
    }

    #[test]
    fn profile_image_preserves_denied_and_malformed() {
        let input = ProfileImageUpdate {
            image: Some("https://example.test/ada.png".to_owned()),
            key: key(),
        };
        let denied = port(Rec::new(
            403,
            "{\"error\":{\"code\":\"INVALID_ORIGIN\",\"message\":\"Update your profile from the current Account or Holding origin.\"}}",
        ));
        assert_eq!(
            run(denied.update_profile_image(&input)),
            Err(AccountError::Unauthorized)
        );
        let malformed = port(Rec::new(200, "{\"status\":false}"));
        assert_eq!(
            run(malformed.update_profile_image(&input)),
            Err(AccountError::Unavailable(
                "malformed profile image in Account response".to_owned()
            ))
        );
        let down = port(Rec::down("connection refused"));
        assert_eq!(
            run(down.update_profile_image(&input)),
            Err(AccountError::Unavailable(
                "connection refused".to_owned()
            ))
        );
    }

    #[test]
    fn profile_image_rejects_invalid_without_transport() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        for image in [
            "".to_owned(),
            "a".repeat(4097),
            "bad\0image".to_owned(),
        ] {
            let input = ProfileImageUpdate {
                image: Some(image),
                key: key(),
            };
            assert_eq!(
                run(p.update_profile_image(&input)),
                Err(AccountError::Invalid(
                    "Review your profile image.".to_owned()
                ))
            );
        }
        let bad_key = ProfileImageUpdate {
            image: Some("https://example.test/ada.png".to_owned()),
            key: "x".to_owned(),
        };
        assert_eq!(
            run(p.update_profile_image(&bad_key)),
            Err(AccountError::Invalid("Review your request.".to_owned()))
        );
        assert!(rec.calls().is_empty());
    }

    fn signed_user_body() -> &'static str {
        "{\"user\":{\"id\":\"user-1\",\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"emailVerified\":true,\"image\":null}}"
    }

    fn sign_in_input() -> SignInInput {
        SignInInput {
            email: " Ada@Example.test ".to_owned(),
            password: "old-password-1".to_owned(),
            revision: Some(3),
            callback_url: Some("/my-profile".to_owned()),
            remember_me: Some(true),
            key: key(),
        }
    }

    #[test]
    fn sign_in_posts_exact_route_body_headers_and_parses_user() {
        let rec = Rec::new(200, signed_user_body());
        let p = port(rec.clone());
        let result = run(p.sign_in_email(&sign_in_input()));
        assert_eq!(
            result,
            Ok(SignedUser {
                id: "user-1".to_owned(),
                name: "Ada Lovelace".to_owned(),
                email: "ada@example.test".to_owned(),
                email_verified: true,
                image: None,
            })
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/sign-in/email"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "email": "ada@example.test",
                "password": "old-password-1",
                "revision": 3,
                "callbackURL": "/my-profile",
                "rememberMe": true,
            })
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(header(&calls[0].headers, "x-erpx-context-company"), None);
    }

    #[test]
    fn sign_in_omits_absent_optionals_and_allows_legacy_password() {
        let rec = Rec::new(
            200,
            "{\"user\":{\"id\":\"user-2\",\"name\":\"Grace Hopper\",\"email\":\"grace@example.test\",\"emailVerified\":false,\"image\":\"https://example.test/grace.png\"}}",
        );
        let p = port(rec.clone());
        let mut input = sign_in_input();
        input.password = "legacy".to_owned();
        input.revision = None;
        input.callback_url = None;
        input.remember_me = None;
        let result = run(p.sign_in_email(&input));
        assert_eq!(
            result,
            Ok(SignedUser {
                id: "user-2".to_owned(),
                name: "Grace Hopper".to_owned(),
                email: "grace@example.test".to_owned(),
                email_verified: false,
                image: Some("https://example.test/grace.png".to_owned()),
            })
        );
        let calls = rec.calls();
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({"email": "ada@example.test", "password": "legacy"})
        );
    }

    #[test]
    fn sign_in_rejects_bad_inputs_without_transport() {
        let rec = Rec::new(200, signed_user_body());
        let p = port(rec.clone());
        let cases = [
            (
                SignInInput {
                    email: "not-an-email".to_owned(),
                    ..sign_in_input()
                },
                Some("Enter a valid email address."),
            ),
            (
                SignInInput {
                    password: String::new(),
                    ..sign_in_input()
                },
                Some("Enter a password of at most 4096 bytes."),
            ),
            (
                SignInInput {
                    password: "x".repeat(129),
                    ..sign_in_input()
                },
                Some("Use a password of at most 128 characters."),
            ),
            (
                SignInInput {
                    password: "\u{1f511}".repeat(65),
                    ..sign_in_input()
                },
                Some("Use a password of at most 128 characters."),
            ),
            (
                SignInInput {
                    revision: Some(-1),
                    ..sign_in_input()
                },
                Some("Review your current saved accounts."),
            ),
            (
                SignInInput {
                    revision: Some(9_007_199_254_740_992),
                    ..sign_in_input()
                },
                Some("Review your current saved accounts."),
            ),
            (
                SignInInput {
                    callback_url: Some("//evil.example.test".to_owned()),
                    ..sign_in_input()
                },
                Some("Choose a relative Account return path."),
            ),
            (
                SignInInput {
                    callback_url: Some("https://evil.example.test/x".to_owned()),
                    ..sign_in_input()
                },
                Some("Choose a relative Account return path."),
            ),
            (
                SignInInput {
                    callback_url: Some("/%2f%2fevil.example".to_owned()),
                    ..sign_in_input()
                },
                Some("Choose a relative Account return path."),
            ),
            (
                SignInInput {
                    callback_url: Some("/%09/evil".to_owned()),
                    ..sign_in_input()
                },
                Some("Choose a relative Account return path."),
            ),
            (
                SignInInput {
                    callback_url: Some("/a b".to_owned()),
                    ..sign_in_input()
                },
                Some("Choose a relative Account return path."),
            ),
            (
                SignInInput {
                    callback_url: Some("/a\tb".to_owned()),
                    ..sign_in_input()
                },
                Some("Choose a relative Account return path."),
            ),
            (
                SignInInput {
                    key: "x".to_owned(),
                    ..sign_in_input()
                },
                None,
            ),
        ];
        for (input, message) in cases {
            let result = run(p.sign_in_email(&input));
            match message {
                Some(message) => assert_eq!(
                    result,
                    Err(AccountError::Invalid(message.to_owned())),
                    "{input:?}"
                ),
                None => assert!(matches!(result, Err(AccountError::Invalid(_)))),
            }
        }
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn sign_in_preserves_denied_conflict_and_malformed() {
        let denied = port(Rec::new(
            401,
            "{\"error\":{\"code\":\"INVALID_EMAIL_OR_PASSWORD\",\"message\":\"Check your email, password or approved Directory sign-in.\"}}",
        ));
        assert_eq!(
            run(denied.sign_in_email(&sign_in_input())),
            Err(AccountError::Unauthorized)
        );
        let forbidden = port(Rec::new(
            403,
            "{\"error\":{\"code\":\"INVALID_ORIGIN\",\"message\":\"Open Account from an approved origin.\"}}",
        ));
        assert_eq!(
            run(forbidden.sign_in_email(&sign_in_input())),
            Err(AccountError::Unauthorized)
        );
        let stale = port(Rec::new(
            409,
            "{\"error\":{\"code\":\"DEVICE_ACCOUNTS_CHANGED\",\"message\":\"Your saved accounts changed. Review the current accounts and try again.\"}}",
        ));
        assert_eq!(
            run(stale.sign_in_email(&sign_in_input())),
            Err(AccountError::Conflict(
                "Your saved accounts changed. Review the current accounts and try again."
                    .to_owned()
            ))
        );
        for body in [
            "{}",
            "{\"user\":{\"id\":\"user-1\",\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"emailVerified\":true,\"image\":null,\"token\":\"secret\"}}",
            "{\"user\":{\"id\":\"user-1\",\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"emailVerified\":\"yes\",\"image\":null}}",
        ] {
            let p = port(Rec::new(200, body));
            assert_eq!(
                run(p.sign_in_email(&sign_in_input())),
                Err(AccountError::Unavailable(
                    "malformed sign-in in Account response".to_owned()
                ))
            );
        }
        let down = port(Rec::down("connection refused"));
        assert_eq!(
            run(down.sign_in_email(&sign_in_input())),
            Err(AccountError::Unavailable("connection refused".to_owned()))
        );
    }

    #[test]
    fn sign_in_same_key_reused_verbatim_on_retry() {
        let rec = Rec::new(200, signed_user_body());
        let p = port(rec.clone());
        let input = sign_in_input();
        assert!(run(p.sign_in_email(&input)).is_ok());
        assert!(run(p.sign_in_email(&input)).is_ok());
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        let first = header(&calls[0].headers, "idempotency-key").map(str::to_owned);
        let second = header(&calls[1].headers, "idempotency-key").map(str::to_owned);
        assert_eq!(first, Some(input.key.clone()));
        assert_eq!(second, first);
        assert_eq!(calls[0].body, calls[1].body);
        assert_eq!(calls[0].url, calls[1].url);
    }

    fn device_accounts_body() -> String {
        "{\"data\":{\"initialized\":true,\"revision\":8,\"maximum\":5,\"accounts\":[{\"handle\":\"11111111-1111-4111-8111-111111111111\",\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"image\":null,\"current\":true},{\"handle\":\"22222222-2222-4222-a222-222222222222\",\"name\":\"Grace Hopper\",\"email\":\"grace@example.test\",\"image\":\"https://example.test/grace.png\",\"current\":false}]}}".to_owned()
    }

    fn device_accounts_snapshot() -> DeviceAccounts {
        DeviceAccounts {
            initialized: true,
            revision: 8,
            maximum: 5,
            accounts: vec![
                DeviceAccount {
                    handle: "11111111-1111-4111-8111-111111111111".to_owned(),
                    name: "Ada Lovelace".to_owned(),
                    email: "ada@example.test".to_owned(),
                    image: None,
                    current: true,
                },
                DeviceAccount {
                    handle: "22222222-2222-4222-a222-222222222222".to_owned(),
                    name: "Grace Hopper".to_owned(),
                    email: "grace@example.test".to_owned(),
                    image: Some("https://example.test/grace.png".to_owned()),
                    current: false,
                },
            ],
        }
    }

    #[test]
    fn device_sign_in_posts_exact_route_body_headers_and_parses_snapshot() {
        let rec = Rec::new(200, &device_accounts_body());
        let p = port(rec.clone());
        let result = run(p.sign_in_device_account(&sign_in_input()));
        assert_eq!(result, Ok(device_accounts_snapshot()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/account/device-accounts/sign-in"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "email": "ada@example.test",
                "password": "old-password-1",
                "revision": 3,
                "callbackURL": "/my-profile",
                "rememberMe": true,
            })
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(header(&calls[0].headers, "x-erpx-context-company"), None);
    }

    #[test]
    fn device_sign_in_omits_absent_optionals_and_allows_legacy_password() {
        let rec = Rec::new(200, &device_accounts_body());
        let p = port(rec.clone());
        let mut input = sign_in_input();
        input.password = "legacy".to_owned();
        input.revision = None;
        input.callback_url = None;
        input.remember_me = None;
        let result = run(p.sign_in_device_account(&input));
        assert_eq!(result, Ok(device_accounts_snapshot()));
        let calls = rec.calls();
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({"email": "ada@example.test", "password": "legacy"})
        );
    }

    #[test]
    fn device_sign_in_rejects_bad_inputs_without_transport() {
        let rec = Rec::new(200, &device_accounts_body());
        let p = port(rec.clone());
        let cases = [
            (
                SignInInput {
                    email: "not-an-email".to_owned(),
                    ..sign_in_input()
                },
                Some("Enter a valid email address."),
            ),
            (
                SignInInput {
                    password: String::new(),
                    ..sign_in_input()
                },
                Some("Enter a password of at most 4096 bytes."),
            ),
            (
                SignInInput {
                    password: "x".repeat(129),
                    ..sign_in_input()
                },
                Some("Use a password of at most 128 characters."),
            ),
            (
                SignInInput {
                    password: "\u{1f511}".repeat(65),
                    ..sign_in_input()
                },
                Some("Use a password of at most 128 characters."),
            ),
            (
                SignInInput {
                    revision: Some(-1),
                    ..sign_in_input()
                },
                Some("Review your current saved accounts."),
            ),
            (
                SignInInput {
                    revision: Some(9_007_199_254_740_992),
                    ..sign_in_input()
                },
                Some("Review your current saved accounts."),
            ),
            (
                SignInInput {
                    callback_url: Some("//evil.example.test".to_owned()),
                    ..sign_in_input()
                },
                Some("Choose a relative Account return path."),
            ),
            (
                SignInInput {
                    key: "x".to_owned(),
                    ..sign_in_input()
                },
                None,
            ),
        ];
        for (input, message) in cases {
            let result = run(p.sign_in_device_account(&input));
            match message {
                Some(message) => assert_eq!(
                    result,
                    Err(AccountError::Invalid(message.to_owned())),
                    "{input:?}"
                ),
                None => assert!(matches!(result, Err(AccountError::Invalid(_)))),
            }
        }
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn device_sign_in_preserves_denied_conflict_limit_and_malformed() {
        let denied = port(Rec::new(
            401,
            "{\"error\":{\"code\":\"SIGN_IN_FAILED\",\"message\":\"Sign-in failed. Check your email, password or approved Directory sign-in.\"}}",
        ));
        assert_eq!(
            run(denied.sign_in_device_account(&sign_in_input())),
            Err(AccountError::Unauthorized)
        );
        let forbidden = port(Rec::new(
            403,
            "{\"error\":{\"code\":\"INVALID_ORIGIN\",\"message\":\"Open Account from an approved origin.\"}}",
        ));
        assert_eq!(
            run(forbidden.sign_in_device_account(&sign_in_input())),
            Err(AccountError::Unauthorized)
        );
        let limit = port(Rec::new(
            409,
            "{\"error\":{\"code\":\"DEVICE_ACCOUNT_LIMIT\",\"message\":\"Remove a saved account before adding another.\"}}",
        ));
        assert_eq!(
            run(limit.sign_in_device_account(&sign_in_input())),
            Err(AccountError::Conflict(
                "Remove a saved account before adding another.".to_owned()
            ))
        );
        let stale = port(Rec::new(
            409,
            "{\"error\":{\"code\":\"DEVICE_ACCOUNTS_CHANGED\",\"message\":\"Your saved accounts changed. Review the current accounts and try again.\"}}",
        ));
        assert_eq!(
            run(stale.sign_in_device_account(&sign_in_input())),
            Err(AccountError::Conflict(
                "Your saved accounts changed. Review the current accounts and try again."
                    .to_owned()
            ))
        );
        for body in [
            "{\"data\":{\"initialized\":true,\"revision\":8,\"maximum\":6,\"accounts\":[]}}",
            "{\"data\":{\"initialized\":true,\"revision\":8,\"maximum\":5,\"accounts\":[{\"handle\":\"11111111-1111-4111-8111-111111111111\",\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"image\":null,\"current\":true},{\"handle\":\"22222222-2222-4222-a222-222222222222\",\"name\":\"Grace Hopper\",\"email\":\"grace@example.test\",\"image\":null,\"current\":true}]}}",
            "{\"data\":{\"initialized\":true,\"revision\":8,\"maximum\":5,\"accounts\":[{\"handle\":\"not-a-handle\",\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"image\":null,\"current\":true}]}}",
        ] {
            let p = port(Rec::new(200, body));
            assert_eq!(
                run(p.sign_in_device_account(&sign_in_input())),
                Err(AccountError::Unavailable(
                    "malformed saved accounts in Account response".to_owned()
                ))
            );
        }
        let down = port(Rec::down("connection refused"));
        assert_eq!(
            run(down.sign_in_device_account(&sign_in_input())),
            Err(AccountError::Unavailable("connection refused".to_owned()))
        );
    }

    #[test]
    fn device_sign_in_same_key_reused_verbatim_on_retry() {
        let rec = Rec::new(200, &device_accounts_body());
        let p = port(rec.clone());
        let input = sign_in_input();
        assert!(run(p.sign_in_device_account(&input)).is_ok());
        assert!(run(p.sign_in_device_account(&input)).is_ok());
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        let first = header(&calls[0].headers, "idempotency-key").map(str::to_owned);
        let second = header(&calls[1].headers, "idempotency-key").map(str::to_owned);
        assert_eq!(first, Some(input.key.clone()));
        assert_eq!(second, first);
        assert_eq!(calls[0].body, calls[1].body);
        assert_eq!(calls[0].url, calls[1].url);
    }

    #[test]
    fn device_list_gets_exact_route_and_parses_snapshot() {
        let rec = Rec::new(200, &device_accounts_body());
        let p = port(rec.clone());
        assert_eq!(
            run(p.list_device_accounts()),
            Ok(device_accounts_snapshot())
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "GET");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/account/device-accounts"
        );
        assert_eq!(calls[0].body, "");
        assert_eq!(header(&calls[0].headers, "x-erpx-context-company"), None);
        let denied = port(Rec::new(
            403,
            "{\"error\":{\"code\":\"INVALID_ORIGIN\",\"message\":\"Open Account from an approved origin.\"}}",
        ));
        assert_eq!(
            run(denied.list_device_accounts()),
            Err(AccountError::Unauthorized)
        );
        let malformed = port(Rec::new(
            200,
            "{\"data\":{\"initialized\":true,\"revision\":8,\"maximum\":6,\"accounts\":[]}}",
        ));
        assert_eq!(
            run(malformed.list_device_accounts()),
            Err(AccountError::Unavailable(
                "malformed saved accounts in Account response".to_owned()
            ))
        );
        let down = port(Rec::down("connection refused"));
        assert_eq!(
            run(down.list_device_accounts()),
            Err(AccountError::Unavailable("connection refused".to_owned()))
        );
    }

    #[test]
    fn device_initialize_posts_exact_route_body_and_headers() {
        let rec = Rec::new(200, &device_accounts_body());
        let p = port(rec.clone());
        let input = DeviceInitializeInput {
            revision: Some(8),
            key: key(),
        };
        assert_eq!(
            run(p.initialize_device_accounts(&input)),
            Ok(device_accounts_snapshot())
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/account/device-accounts/initialize"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(body, serde_json::json!({"revision": 8}));
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(header(&calls[0].headers, "x-erpx-context-company"), None);
        let rec2 = Rec::new(200, &device_accounts_body());
        let p2 = port(rec2.clone());
        assert!(
            run(p2.initialize_device_accounts(&DeviceInitializeInput {
                revision: None,
                key: key(),
            }))
            .is_ok()
        );
        assert_eq!(rec2.calls()[0].body, "{}");
        let blocked = Rec::new(200, &device_accounts_body());
        let pb = port(blocked.clone());
        assert_eq!(
            run(pb.initialize_device_accounts(&DeviceInitializeInput {
                revision: Some(-1),
                key: key(),
            })),
            Err(AccountError::Invalid(
                "Review your current saved accounts.".to_owned()
            ))
        );
        assert_eq!(
            run(pb.initialize_device_accounts(&DeviceInitializeInput {
                revision: Some(8),
                key: "x".to_owned(),
            })),
            Err(AccountError::Invalid("Review your request.".to_owned()))
        );
        assert!(blocked.calls().is_empty());
    }

    #[test]
    fn device_active_posts_exact_route_body_and_headers() {
        let rec = Rec::new(200, &device_accounts_body());
        let p = port(rec.clone());
        let input = DeviceSelection {
            handle: "22222222-2222-4222-a222-222222222222".to_owned(),
            revision: 8,
            key: key(),
        };
        assert_eq!(
            run(p.set_active_device(&input)),
            Ok(device_accounts_snapshot())
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/account/device-accounts/active"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "handle": "22222222-2222-4222-a222-222222222222",
                "revision": 8,
            })
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(header(&calls[0].headers, "x-erpx-context-company"), None);
        let stale = port(Rec::new(
            409,
            "{\"error\":{\"code\":\"DEVICE_ACCOUNTS_CHANGED\",\"message\":\"Your saved accounts changed. Review the current accounts and try again.\"}}",
        ));
        assert_eq!(
            run(stale.set_active_device(&input)),
            Err(AccountError::Conflict(
                "Your saved accounts changed. Review the current accounts and try again."
                    .to_owned()
            ))
        );
        let blocked = Rec::new(200, &device_accounts_body());
        let pb = port(blocked.clone());
        assert_eq!(
            run(pb.set_active_device(&DeviceSelection {
                handle: "not-a-handle".to_owned(),
                revision: 8,
                key: key(),
            })),
            Err(AccountError::Invalid(
                "Review your current saved accounts.".to_owned()
            ))
        );
        assert_eq!(
            run(pb.set_active_device(&DeviceSelection {
                handle: "22222222-2222-4222-a222-222222222222".to_owned(),
                revision: -1,
                key: key(),
            })),
            Err(AccountError::Invalid(
                "Review your current saved accounts.".to_owned()
            ))
        );
        assert!(blocked.calls().is_empty());
    }

    fn verify_token_input() -> VerifyEmailTokenInput {
        VerifyEmailTokenInput {
            token: "c".repeat(64),
            callback_url: Some("/onboarding".to_owned()),
            revision: Some(0),
            key: key(),
        }
    }

    #[test]
    fn verify_token_posts_exact_route_body_headers_and_parses_user() {
        let rec = Rec::new(200, signed_user_body());
        let p = port(rec.clone());
        let result = run(p.verify_email_token(&verify_token_input()));
        assert_eq!(
            result,
            Ok(SignedUser {
                id: "user-1".to_owned(),
                name: "Ada Lovelace".to_owned(),
                email: "ada@example.test".to_owned(),
                email_verified: true,
                image: None,
            })
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/verify-email"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "token": "c".repeat(64),
                "callbackURL": "/onboarding",
                "revision": 0,
            })
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(header(&calls[0].headers, "x-erpx-context-company"), None);
    }

    #[test]
    fn verify_token_rejects_bad_inputs_without_transport() {
        let rec = Rec::new(200, signed_user_body());
        let p = port(rec.clone());
        let link = "This link expired, was replaced or was already used. Request a new link.";
        let relative = "Choose a relative Account return path.";
        let valid = "Choose a valid Account return path.";
        let cases = [
            (
                VerifyEmailTokenInput {
                    token: "short".to_owned(),
                    ..verify_token_input()
                },
                link,
            ),
            (
                VerifyEmailTokenInput {
                    token: "A".repeat(64),
                    ..verify_token_input()
                },
                link,
            ),
            (
                VerifyEmailTokenInput {
                    callback_url: Some("https://evil.example.test/x".to_owned()),
                    ..verify_token_input()
                },
                relative,
            ),
            (
                VerifyEmailTokenInput {
                    callback_url: Some("/x y".to_owned()),
                    ..verify_token_input()
                },
                relative,
            ),
            (
                VerifyEmailTokenInput {
                    callback_url: Some(format!("/{}", "a".repeat(4096))),
                    ..verify_token_input()
                },
                relative,
            ),
            (
                VerifyEmailTokenInput {
                    callback_url: Some("/%2f%2fevil.example.test".to_owned()),
                    ..verify_token_input()
                },
                valid,
            ),
            (
                VerifyEmailTokenInput {
                    callback_url: Some("/x%zz".to_owned()),
                    ..verify_token_input()
                },
                valid,
            ),
            (
                VerifyEmailTokenInput {
                    revision: Some(-1),
                    ..verify_token_input()
                },
                "Review your current saved accounts.",
            ),
        ];
        for (input, message) in cases {
            assert_eq!(
                run(p.verify_email_token(&input)),
                Err(AccountError::Invalid(message.to_owned())),
                "{input:?}"
            );
        }
        let bad_key = VerifyEmailTokenInput {
            key: "x".to_owned(),
            ..verify_token_input()
        };
        assert!(matches!(
            run(p.verify_email_token(&bad_key)),
            Err(AccountError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn verify_token_preserves_denied_conflict_and_malformed() {
        let denied = port(Rec::new(
            401,
            "{\"error\":{\"code\":\"ACCOUNT_PROOF_UNAVAILABLE\",\"message\":\"This link expired, was replaced or was already used. Request a new link.\"}}",
        ));
        assert_eq!(
            run(denied.verify_email_token(&verify_token_input())),
            Err(AccountError::Unauthorized)
        );
        let stale = port(Rec::new(
            409,
            "{\"error\":{\"code\":\"DEVICE_ACCOUNTS_CHANGED\",\"message\":\"Your saved accounts changed. Review the current accounts and try again.\"}}",
        ));
        assert_eq!(
            run(stale.verify_email_token(&verify_token_input())),
            Err(AccountError::Conflict(
                "Your saved accounts changed. Review the current accounts and try again."
                    .to_owned()
            ))
        );
        let malformed = port(Rec::new(
            200,
            "{\"user\":{\"id\":\"user-1\",\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"emailVerified\":true,\"image\":null},\"session\":\"secret\"}",
        ));
        assert_eq!(
            run(malformed.verify_email_token(&verify_token_input())),
            Err(AccountError::Unavailable(
                "malformed email verification in Account response".to_owned()
            ))
        );
        let down = port(Rec::down("connection refused"));
        assert_eq!(
            run(down.verify_email_token(&verify_token_input())),
            Err(AccountError::Unavailable("connection refused".to_owned()))
        );
    }

    #[test]
    fn verify_token_rejects_unverified_user_response() {
        let unverified = port(Rec::new(
            200,
            "{\"user\":{\"id\":\"user-1\",\"name\":\"Ada Lovelace\",\"email\":\"ada@example.test\",\"emailVerified\":false,\"image\":null}}",
        ));
        assert_eq!(
            run(unverified.verify_email_token(&verify_token_input())),
            Err(AccountError::Unavailable(
                "malformed email verification in Account response".to_owned()
            ))
        );
    }

    #[test]
    fn verify_token_same_key_reused_verbatim_on_retry() {
        let rec = Rec::new(200, signed_user_body());
        let p = port(rec.clone());
        let input = verify_token_input();
        assert!(run(p.verify_email_token(&input)).is_ok());
        assert!(run(p.verify_email_token(&input)).is_ok());
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        let first = header(&calls[0].headers, "idempotency-key").map(str::to_owned);
        let second = header(&calls[1].headers, "idempotency-key").map(str::to_owned);
        assert_eq!(first, Some(input.key.clone()));
        assert_eq!(second, first);
        assert_eq!(calls[0].body, calls[1].body);
        assert_eq!(calls[0].url, calls[1].url);
    }

    fn verify_password_input() -> VerifyPasswordInput {
        VerifyPasswordInput {
            password: "old-password-1".to_owned(),
            key: key(),
        }
    }

    #[test]
    fn verify_password_posts_exact_route_body_and_headers() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let result = run(p.verify_password(&verify_password_input()));
        assert_eq!(
            result,
            Ok(SessionReceipt { status: true })
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/verify-password"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({ "password": "old-password-1" })
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
    }

    #[test]
    fn verify_password_rejects_bad_inputs_without_transport() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        assert_eq!(
            run(p.verify_password(&VerifyPasswordInput {
                password: String::new(),
                key: key(),
            })),
            Err(AccountError::Invalid(
                "Enter a password of at most 4096 bytes.".to_owned()
            ))
        );
        assert_eq!(
            run(p.verify_password(&VerifyPasswordInput {
                password: "a".repeat(129),
                key: key(),
            })),
            Err(AccountError::Invalid(
                "Use a password of at most 128 characters.".to_owned()
            ))
        );
        assert_eq!(
            run(p.verify_password(&VerifyPasswordInput {
                password: "old-password-1".to_owned(),
                key: "x".to_owned(),
            })),
            Err(AccountError::Invalid("Review your request.".to_owned()))
        );
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn verify_password_preserves_denied_invalid_and_malformed() {
        let wrong = Rec::new(
            400,
            "{\"error\":{\"code\":\"INVALID_PASSWORD\",\"message\":\"Invalid password\"}}",
        );
        let p = port(wrong);
        assert_eq!(
            run(p.verify_password(&verify_password_input())),
            Err(AccountError::Invalid("Invalid password".to_owned()))
        );
        let denied = Rec::new(
            401,
            "{\"error\":{\"code\":\"SIGN_IN_REQUIRED\",\"message\":\"Sign-in required.\"}}",
        );
        let p = port(denied);
        assert_eq!(
            run(p.verify_password(&verify_password_input())),
            Err(AccountError::Unauthorized)
        );
        let forbidden = Rec::new(
            403,
            "{\"error\":{\"code\":\"INVALID_ORIGIN\",\"message\":\"Run this action from the current Account or Holding origin.\"}}",
        );
        let p = port(forbidden);
        assert_eq!(
            run(p.verify_password(&verify_password_input())),
            Err(AccountError::Unauthorized)
        );
        let malformed = Rec::new(200, "{\"status\":false}");
        let p = port(malformed);
        assert_eq!(
            run(p.verify_password(&verify_password_input())),
            Err(AccountError::Unavailable(
                "malformed password confirmation in Account response".to_owned()
            ))
        );
        let down = port(Rec::down("connection refused"));
        assert_eq!(
            run(down.verify_password(&verify_password_input())),
            Err(AccountError::Unavailable("connection refused".to_owned()))
        );
    }

    #[test]
    fn verify_password_same_key_reused_verbatim_on_retry() {
        let rec = Rec::new(200, "{\"status\":true}");
        let p = port(rec.clone());
        let input = verify_password_input();
        assert!(run(p.verify_password(&input)).is_ok());
        assert!(run(p.verify_password(&input)).is_ok());
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        let first = header(&calls[0].headers, "idempotency-key").map(str::to_owned);
        let second = header(&calls[1].headers, "idempotency-key").map(str::to_owned);
        assert_eq!(first, Some(input.key.clone()));
        assert_eq!(second, first);
        assert_eq!(calls[0].body, calls[1].body);
        assert_eq!(calls[0].url, calls[1].url);
    }

    fn directory_input() -> DirectorySignInInput {
        DirectorySignInInput {
            connection_id: "123e4567-e89b-42d3-a456-426614174000".to_owned(),
            username: "ada".to_owned(),
            password: "correct horse battery staple".to_owned(),
            revision: None,
            key: key(),
        }
    }

    #[test]
    fn directory_sign_in_posts_exact_route_body_and_headers() {
        let rec = Rec::new(200, "{\"success\":true}");
        let p = port(rec.clone());
        let result = run(p.sign_in_directory(&directory_input()));
        assert_eq!(result, Ok(DirectoryReceipt { success: true }));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/auth/directory/sign-in"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "connectionId": "123e4567-e89b-42d3-a456-426614174000",
                "username": "ada",
                "password": "correct horse battery staple",
            })
        );
        assert_eq!(
            header(&calls[0].headers, "idempotency-key"),
            Some(key().as_str())
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(header(&calls[0].headers, "accept"), Some("application/json"));
        assert_eq!(header(&calls[0].headers, "x-erpx-context-company"), None);
    }

    #[test]
    fn directory_sign_in_with_revision_posts_revision() {
        let rec = Rec::new(200, "{\"success\":true}");
        let p = port(rec.clone());
        let mut input = directory_input();
        input.revision = Some(7);
        assert!(run(p.sign_in_directory(&input)).is_ok());
        let calls = rec.calls();
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(body.get("revision"), Some(&Value::Number(7.into())));
    }

    #[test]
    fn directory_sign_in_same_key_reused_verbatim_on_retry() {
        let rec = Rec::new(200, "{\"success\":true}");
        let p = port(rec.clone());
        let input = directory_input();
        assert!(run(p.sign_in_directory(&input)).is_ok());
        assert!(run(p.sign_in_directory(&input)).is_ok());
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        let first = header(&calls[0].headers, "idempotency-key").map(str::to_owned);
        let second = header(&calls[1].headers, "idempotency-key").map(str::to_owned);
        assert_eq!(first, Some(input.key.clone()));
        assert_eq!(second, first);
        assert_eq!(calls[0].body, calls[1].body);
        assert_eq!(calls[0].url, calls[1].url);
    }

    #[test]
    fn directory_sign_in_rejects_invalid_inputs_without_transport() {
        let rec = Rec::new(200, "{\"success\":true}");
        let p = port(rec.clone());
        let mut bad_connection = directory_input();
        bad_connection.connection_id = "not-a-uuid".to_owned();
        assert_eq!(
            run(p.sign_in_directory(&bad_connection)),
            Err(AccountError::Invalid(
                "Choose an approved directory connection.".to_owned()
            ))
        );
        let mut bad_version = directory_input();
        bad_version.connection_id = "123e4567-e89b-92d3-a456-426614174000".to_owned();
        assert!(matches!(
            run(p.sign_in_directory(&bad_version)),
            Err(AccountError::Invalid(_))
        ));
        let mut bad_variant = directory_input();
        bad_variant.connection_id = "123e4567-e89b-42d3-c456-426614174000".to_owned();
        assert!(matches!(
            run(p.sign_in_directory(&bad_variant)),
            Err(AccountError::Invalid(_))
        ));
        let mut empty_user = directory_input();
        empty_user.username = String::new();
        assert_eq!(
            run(p.sign_in_directory(&empty_user)),
            Err(AccountError::Invalid(
                "Enter your directory credentials.".to_owned()
            ))
        );
        let mut long_user = directory_input();
        long_user.username = "\u{1f600}".repeat(101);
        assert!(matches!(
            run(p.sign_in_directory(&long_user)),
            Err(AccountError::Invalid(_))
        ));
        let mut empty_password = directory_input();
        empty_password.password = String::new();
        assert!(matches!(
            run(p.sign_in_directory(&empty_password)),
            Err(AccountError::Invalid(_))
        ));
        let mut long_password = directory_input();
        long_password.password = "\u{1f600}".repeat(513);
        assert!(matches!(
            run(p.sign_in_directory(&long_password)),
            Err(AccountError::Invalid(_))
        ));
        let mut bad_revision = directory_input();
        bad_revision.revision = Some(-1);
        assert_eq!(
            run(p.sign_in_directory(&bad_revision)),
            Err(AccountError::Invalid(
                "Review your current saved accounts.".to_owned()
            ))
        );
        let mut huge_revision = directory_input();
        huge_revision.revision = Some(9_007_199_254_740_992);
        assert!(matches!(
            run(p.sign_in_directory(&huge_revision)),
            Err(AccountError::Invalid(_))
        ));
        let mut bad_key = directory_input();
        bad_key.key = "x".to_owned();
        assert!(matches!(
            run(p.sign_in_directory(&bad_key)),
            Err(AccountError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn directory_sign_in_accepts_boundary_credentials_and_nil_max_uuid() {
        for connection_id in [
            "00000000-0000-0000-0000-000000000000",
            "ffffffff-ffff-ffff-ffff-ffffffffffff",
        ] {
            let rec = Rec::new(200, "{\"success\":true}");
            let p = port(rec.clone());
            let mut input = directory_input();
            input.connection_id = connection_id.to_owned();
            input.username = "\u{1f600}".repeat(100);
            input.password = "\u{1f600}".repeat(512);
            input.revision = Some(9_007_199_254_740_991);
            assert_eq!(
                run(p.sign_in_directory(&input)),
                Ok(DirectoryReceipt { success: true })
            );
            assert_eq!(rec.calls().len(), 1);
        }
    }

    #[test]
    fn directory_sign_in_preserves_denied_malformed_and_transport() {
        let denied = Rec::new(
            401,
            "{\"error\":{\"code\":\"INVALID_CREDENTIALS\",\"message\":\"Invalid username or password.\"}}",
        );
        let p = port(denied);
        assert_eq!(
            run(p.sign_in_directory(&directory_input())),
            Err(AccountError::Unauthorized)
        );
        let forbidden = Rec::new(
            403,
            "{\"error\":{\"code\":\"DIRECTORY_MODE_UNAVAILABLE\",\"message\":\"This Directory sign-in method is unavailable.\"}}",
        );
        let p = port(forbidden);
        assert_eq!(
            run(p.sign_in_directory(&directory_input())),
            Err(AccountError::Unauthorized)
        );
        for body in [
            "{\"success\":false}",
            "{\"status\":true}",
            "{\"success\":true,\"extra\":1}",
            "{}",
        ] {
            let malformed = Rec::new(200, body);
            let p = port(malformed);
            assert_eq!(
                run(p.sign_in_directory(&directory_input())),
                Err(AccountError::Unavailable(
                    "malformed directory sign-in in Account response".to_owned()
                ))
            );
        }
        let down = port(Rec::down("connection refused"));
        assert_eq!(
            run(down.sign_in_directory(&directory_input())),
            Err(AccountError::Unavailable("connection refused".to_owned()))
        );
    }

    fn invite_port(rec: Rec) -> HttpAccountPort<Rec> {
        HttpAccountPort::with_holding(
            "https://account.example.test",
            vec![
                ("cookie".to_owned(), "session=abc".to_owned()),
                ("x-erpx-context-company".to_owned(), "co-stale".to_owned()),
                ("x-erpx-context-holding".to_owned(), "holding-stale".to_owned()),
                ("x-erpx-context-branch".to_owned(), "branch-stale".to_owned()),
                ("x-custom".to_owned(), "keep".to_owned()),
            ],
            rec,
            "acme",
        )
    }

    fn invite_scope() -> InvitationListScope {
        InvitationListScope {
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
        }
    }

    const INVITE_LIST_BODY: &str = r#"{"invitations":[{"id":"inv-1","person_id":"person-1","email":"ada@example.test","status":"pending","expires_at":1800000000000,"delivery_state":"sent","attempts":2,"error":null,"sent_at":1790000000000},{"id":"inv-2","person_id":"person-2","email":"grace@example.test","status":"expired","expires_at":1800000000000,"delivery_state":null,"attempts":null,"error":"delivery_failed","sent_at":null}]}"#;

    fn sample_invitations() -> Vec<InvitationListItem> {
        vec![
            InvitationListItem {
                id: "inv-1".to_owned(),
                person_id: "person-1".to_owned(),
                email: "ada@example.test".to_owned(),
                status: "pending".to_owned(),
                expires_at: 1_800_000_000_000,
                delivery_state: Some("sent".to_owned()),
                attempts: Some(2),
                error: None,
                sent_at: Some(1_790_000_000_000),
            },
            InvitationListItem {
                id: "inv-2".to_owned(),
                person_id: "person-2".to_owned(),
                email: "grace@example.test".to_owned(),
                status: "expired".to_owned(),
                expires_at: 1_800_000_000_000,
                delivery_state: None,
                attempts: None,
                error: Some("delivery_failed".to_owned()),
                sent_at: None,
            },
        ]
    }

    #[test]
    fn invitation_list_reads_exact_route_scope_headers_and_parses_items() {
        let rec = Rec::new(200, INVITE_LIST_BODY);
        let got = run(invite_port(rec.clone()).list_invitations(&invite_scope()));
        assert_eq!(got, Ok(sample_invitations()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "GET");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/holdings/acme/account/invitations"
        );
        assert_eq!(header(&calls[0].headers, "cookie"), Some("session=abc"));
        assert_eq!(header(&calls[0].headers, "x-custom"), Some("keep"));
        assert_eq!(header(&calls[0].headers, "accept"), Some("application/json"));
        assert_eq!(
            header(&calls[0].headers, "x-erpx-context-holding"),
            Some("holding-1")
        );
        assert_eq!(
            header(&calls[0].headers, "x-erpx-context-company"),
            Some("company-1")
        );
        assert_eq!(
            header(&calls[0].headers, "x-erpx-context-branch"),
            Some("branch-1")
        );
        assert_eq!(
            calls[0]
                .headers
                .iter()
                .filter(|(name, value)| {
                    name.eq_ignore_ascii_case("x-erpx-context-company") && value == "co-stale"
                })
                .count(),
            0
        );
        for (name, value) in [
            ("x-erpx-context-holding", "holding-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-branch", "branch-1"),
        ] {
            let seen: Vec<&str> = calls[0]
                .headers
                .iter()
                .filter(|(seen_name, _)| seen_name.eq_ignore_ascii_case(name))
                .map(|(_, seen_value)| seen_value.as_str())
                .collect();
            assert_eq!(seen, vec![value], "{name}");
        }
    }

    #[test]
    fn invitation_list_omits_branch_header_when_absent() {
        let rec = Rec::new(200, r#"{"invitations":[]}"#);
        let mut scope = invite_scope();
        scope.branch_id = None;
        assert_eq!(
            run(invite_port(rec.clone()).list_invitations(&scope)),
            Ok(Vec::new())
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(header(&calls[0].headers, "x-erpx-context-branch"), None);
    }

    #[test]
    fn invitation_list_rejects_bad_slug_and_scope_without_transport() {
        #[derive(Clone, Copy, Debug)]
        enum ScopeMut {
            Holding,
            Company,
            Branch,
            BranchEmpty,
        }
        let invalid = AccountError::Invalid(
            "Open a workspace to view activation invitations.".to_owned(),
        );
        let rec = Rec::new(200, INVITE_LIST_BODY);
        assert_eq!(
            run(port(rec.clone()).list_invitations(&invite_scope())),
            Err(invalid.clone())
        );
        assert!(rec.calls().is_empty());
        let bad_slug = HttpAccountPort::with_holding(
            "https://account.example.test",
            Vec::new(),
            rec.clone(),
            "Acme",
        );
        assert_eq!(
            run(bad_slug.list_invitations(&invite_scope())),
            Err(invalid.clone())
        );
        assert!(rec.calls().is_empty());
        for mutate in [
            ScopeMut::Holding,
            ScopeMut::Company,
            ScopeMut::Branch,
            ScopeMut::BranchEmpty,
        ] {
            let rec = Rec::new(200, INVITE_LIST_BODY);
            let mut scope = invite_scope();
            match mutate {
                ScopeMut::Holding => scope.holding_id = "bad holding".to_owned(),
                ScopeMut::Company => scope.company_id = String::new(),
                ScopeMut::Branch => scope.branch_id = Some("br/1".to_owned()),
                ScopeMut::BranchEmpty => scope.branch_id = Some(String::new()),
            }
            assert_eq!(
                run(invite_port(rec.clone()).list_invitations(&scope)),
                Err(invalid.clone()),
                "{mutate:?}"
            );
            assert!(rec.calls().is_empty(), "{mutate:?}");
        }
    }

    #[test]
    fn invitation_list_preserves_denied_not_found_and_transport() {
        for status in [401, 403] {
            let rec = Rec::new(
                status,
                r#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in required."}}"#,
            );
            assert_eq!(
                run(invite_port(rec).list_invitations(&invite_scope())),
                Err(AccountError::Unauthorized),
                "{status}"
            );
        }
        let missing = Rec::new(404, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#);
        assert_eq!(
            run(invite_port(missing).list_invitations(&invite_scope())),
            Err(AccountError::NotFound)
        );
        let down = invite_port(Rec::down("connection refused"));
        assert_eq!(
            run(down.list_invitations(&invite_scope())),
            Err(AccountError::Unavailable("connection refused".to_owned()))
        );
    }

    #[test]
    fn invitation_list_rejects_malformed_without_fabricating() {
        let mut many = String::from(r#"{"invitations":["#);
        for index in 0..101 {
            if index > 0 {
                many.push(',');
            }
            many.push_str(&format!(
                r#"{{"id":"inv-{index}","person_id":"person-1","email":"ada@example.test","status":"pending","expires_at":1,"delivery_state":null,"attempts":null,"error":null,"sent_at":null}}"#
            ));
        }
        many.push_str("]}");
        let bodies = [
            "not json".to_owned(),
            r#"{"data":{"invitations":[]}}"#.to_owned(),
            r#"{"invitations":[{"id":"inv-1","person_id":"person-1","email":"ada@example.test","status":"pending","expires_at":1,"delivery_state":null,"error":null,"sent_at":null}]}"#.to_owned(),
            r#"{"invitations":[{"id":"inv-1","person_id":"person-1","email":"ada@example.test","status":"pending","expires_at":-1,"delivery_state":null,"attempts":null,"error":null,"sent_at":null}]}"#.to_owned(),
            r#"{"invitations":[{"id":"inv-1","person_id":"person-1","email":"ada@example.test","status":"pending","expires_at":1,"delivery_state":"","attempts":null,"error":null,"sent_at":null}]}"#.to_owned(),
            r#"{"invitations":[{"id":"inv-1","person_id":"person-1","email":"ada@example.test","status":"pending","expires_at":1,"delivery_state":null,"attempts":-2,"error":null,"sent_at":null}]}"#.to_owned(),
            r#"{"invitations":[{"id":"inv-1","person_id":"person-1","email":"","status":"pending","expires_at":1,"delivery_state":null,"attempts":null,"error":null,"sent_at":null}]}"#.to_owned(),
            r#"{"invitations":[{"id":"inv-1","person_id":"person-1","email":"ada@example.test","status":"pending","expires_at":1,"delivery_state":null,"attempts":null,"error":null,"sent_at":null},{"id":"inv-1","person_id":"person-2","email":"grace@example.test","status":"pending","expires_at":1,"delivery_state":null,"attempts":null,"error":null,"sent_at":null}]}"#.to_owned(),
            many,
        ];
        for body in bodies {
            let rec = Rec::new(200, &body);
            let got = run(invite_port(rec).list_invitations(&invite_scope()));
            assert!(
                matches!(got, Err(AccountError::Unavailable(_))),
                "{body}: {got:?}"
            );
        }
    }

    fn work_query() -> WorkContextQuery {
        WorkContextQuery {
            from: "/holdings/acme/front".to_owned(),
            company_id: Some("co-1".to_owned()),
        }
    }

    const WORK_READY_BODY: &str = r#"{"data":{"user":{"id":"user-1","name":"Ada Lovelace","email":"ada@example.test"},"from":"/holdings/acme/front","status":"ready","sameWorkspace":true,"canUseWorkspace":true,"requiresWorkspaceSelection":false,"choices":[{"kind":"holding","holdingSlug":"acme","label":"Acme Group","companies":[{"id":"co-1","label":"Acme Ltd","destination":"/holdings/acme","switchEndpoint":"/api/v1/holdings/acme/companies/active","branches":[{"kind":"branch","id":"br-1","label":"Bangkok","destination":"/holdings/acme/branches/bangkok","departments":[{"kind":"department","id":"dept-1","label":"Sales","destination":"/holdings/acme/branches/bangkok/departments/sales"}],"brand":{"label":"Bangkok","initials":"B"}}],"departments":[]}],"brand":{"label":"Acme Group","initials":"AG","primaryUrl":"/api/public/holdings/acme/media-publications/pub-1/content"}}],"current":{"kind":"branch","holdingSlug":"acme","companyId":"co-1","branchId":"br-1"},"canManageErpx":false,"assignments":[{"id":"asg-1","version":3,"label":"Finance","validUntil":1800000000000,"role":"finance","companyId":"co-1","branchId":"br-1","modules":["finance"],"scopeKind":"branch","scopeNodeId":"br-1"}],"assignmentId":"asg-1","revision":7,"context":{"userId":"user-1","companyId":"co-1","assignmentId":"asg-1","revision":7}}}"#;

    fn sample_work_ready() -> WorkContext {
        WorkContext {
            user: WorkContextUser {
                id: "user-1".to_owned(),
                name: "Ada Lovelace".to_owned(),
                email: "ada@example.test".to_owned(),
            },
            from: "/holdings/acme/front".to_owned(),
            status: "ready".to_owned(),
            same_workspace: true,
            can_use_workspace: true,
            requires_workspace_selection: false,
            current: Some(WorkCurrent::Branch {
                holding_slug: "acme".to_owned(),
                company_id: "co-1".to_owned(),
                branch_id: "br-1".to_owned(),
            }),
            can_manage_erpx: false,
            assignments: vec![WorkAssignment {
                id: "asg-1".to_owned(),
                role: "finance".to_owned(),
                scope_kind: "branch".to_owned(),
                company_id: Some("co-1".to_owned()),
                scope_node_id: Some("br-1".to_owned()),
            }],
            assignment_id: Some("asg-1".to_owned()),
            revision: 7,
            context: Some(WorkContextRef {
                user_id: "user-1".to_owned(),
                company_id: "co-1".to_owned(),
                assignment_id: "asg-1".to_owned(),
                revision: 7,
            }),
            problem: None,
            choices: vec![WorkChoice::Holding {
                holding_slug: "acme".to_owned(),
                label: "Acme Group".to_owned(),
                companies: vec![WorkChoiceCompany {
                    id: "co-1".to_owned(),
                    label: "Acme Ltd".to_owned(),
                    destination: Some("/holdings/acme".to_owned()),
                    branches: vec![WorkChoiceBranch {
                        id: "br-1".to_owned(),
                        label: "Bangkok".to_owned(),
                        destination: Some("/holdings/acme/branches/bangkok".to_owned()),
                        departments: vec![WorkChoiceDepartment {
                            id: "dept-1".to_owned(),
                            label: "Sales".to_owned(),
                            destination:
                                "/holdings/acme/branches/bangkok/departments/sales".to_owned(),
                        }],
                    }],
                    departments: Vec::new(),
                }],
            }],
        }
    }

    const WORK_PLATFORM_BODY: &str = r#"{"data":{"user":{"id":"user-1","name":"Ada Lovelace","email":"ada@example.test"},"from":"/platform/manage","status":"ready","sameWorkspace":true,"canUseWorkspace":true,"requiresWorkspaceSelection":false,"choices":[],"current":{"kind":"platform"},"canManageErpx":true,"assignments":[{"id":"pa-1","role":"platform_admin","companyId":null,"branchId":null,"modules":["manage"],"scopeKind":"platform","scopeNodeId":null}],"assignmentId":"pa-1","revision":0,"context":{"userId":"user-1","companyId":"platform","assignmentId":"pa-1","revision":0}}}"#;

    const WORK_ROLE_BODY: &str = r#"{"data":{"user":{"id":"user-1","name":"Ada Lovelace","email":"ada@example.test"},"from":"/holdings/acme/front","status":"role-required","sameWorkspace":false,"canUseWorkspace":false,"requiresWorkspaceSelection":false,"choices":[{"kind":"holding","holdingSlug":"acme","label":"Acme Group","companies":[{"id":"co-1","label":"Acme Ltd","branches":[],"departments":[]}],"brand":{"label":"Acme Group","initials":"AG"}}],"current":{"kind":"holding","holdingSlug":"acme","companyId":"co-1"},"canManageErpx":false,"assignments":[{"id":"asg-1","version":3,"label":"Finance","validUntil":1800000000000,"role":"finance","companyId":"co-1","branchId":null,"modules":["finance"],"scopeKind":"holding","scopeNodeId":null}],"assignmentId":null,"revision":0,"context":null,"problem":{"code":"WORK_ROLE_REQUIRED","message":"Choose an available role for this workspace."}}}"#;

    #[test]
    fn work_context_reads_exact_route_query_and_parses_ready_holding() {
        let rec = Rec::new(200, WORK_READY_BODY);
        let got = run(port(rec.clone()).get_work_context(&work_query()));
        assert_eq!(got, Ok(sample_work_ready()));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "GET");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/account/work-context?from=%2Fholdings%2Facme%2Ffront&companyId=co-1"
        );
        assert_eq!(header(&calls[0].headers, "accept"), Some("application/json"));
        assert_eq!(header(&calls[0].headers, "cookie"), Some("session=abc"));
    }

    #[test]
    fn work_context_parses_platform_ready_without_company_and_role_required() {
        let rec = Rec::new(200, WORK_PLATFORM_BODY);
        let query = WorkContextQuery {
            from: "/platform/manage".to_owned(),
            company_id: None,
        };
        let got = run(port(rec.clone()).get_work_context(&query));
        let ready = got.expect("platform ready parses");
        assert_eq!(ready.current, Some(WorkCurrent::Platform));
        assert_eq!(ready.assignments.len(), 1);
        assert_eq!(ready.assignments[0].company_id, None);
        assert_eq!(ready.assignments[0].scope_node_id, None);
        assert!(ready.can_manage_erpx);
        let calls = rec.calls();
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/account/work-context?from=%2Fplatform%2Fmanage"
        );
        let rec = Rec::new(200, WORK_ROLE_BODY);
        let got = run(port(rec).get_work_context(&work_query()));
        let role = got.expect("role required parses");
        assert_eq!(role.status, "role-required");
        assert_eq!(role.assignment_id, None);
        assert_eq!(role.context, None);
        assert_eq!(
            role.problem,
            Some(WorkProblem {
                code: "WORK_ROLE_REQUIRED".to_owned(),
                message: "Choose an available role for this workspace.".to_owned(),
            })
        );
        assert_eq!(
            role.current,
            Some(WorkCurrent::Holding {
                holding_slug: "acme".to_owned(),
                company_id: "co-1".to_owned(),
            })
        );
        assert_eq!(role.choices.len(), 1);
    }

    #[test]
    fn work_context_rejects_bad_queries_without_transport() {
        let bad_from = [
            "",
            "/settings",
            "holdings/acme/front",
            "/holdings/",
            "/holdings//front",
            "/platform/",
            "/holdings/ac me",
            "/holdings/acme\\front",
            "/holdings/acme%2ffront",
            "/holdings/acme%zz",
        ];
        for from in bad_from {
            let rec = Rec::new(200, WORK_READY_BODY);
            let query = WorkContextQuery {
                from: from.to_owned(),
                company_id: Some("co-1".to_owned()),
            };
            let got = run(port(rec.clone()).get_work_context(&query));
            assert_eq!(
                got,
                Err(AccountError::Invalid(
                    "Use the current workspace page.".to_owned()
                )),
                "{from}"
            );
            assert!(rec.calls().is_empty(), "{from}");
        }
        for company_id in ["".to_owned(), "c".repeat(129)] {
            let rec = Rec::new(200, WORK_READY_BODY);
            let query = WorkContextQuery {
                from: "/holdings/acme/front".to_owned(),
                company_id: Some(company_id),
            };
            let got = run(port(rec.clone()).get_work_context(&query));
            assert_eq!(
                got,
                Err(AccountError::Invalid(
                    "Use the current workspace page.".to_owned()
                ))
            );
            assert!(rec.calls().is_empty());
        }
        assert!(work_from_ok("/holdings/acme/front?x=1#top"));
        assert!(work_from_ok("/platform/manage"));
        assert!(!work_from_ok("/holdings/"));
    }

    #[test]
    fn work_context_preserves_denied_not_found_invalid_and_transport() {
        let denied = run(port(Rec::new(
            401,
            r#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in again."}}"#,
        ))
        .get_work_context(&work_query()));
        assert_eq!(denied, Err(AccountError::Unauthorized));
        let missing = run(port(Rec::new(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ))
        .get_work_context(&work_query()));
        assert_eq!(missing, Err(AccountError::NotFound));
        let invalid = run(port(Rec::new(
            422,
            r#"{"error":{"code":"INVALID_WORKSPACE","message":"Use the current workspace page."}}"#,
        ))
        .get_work_context(&work_query()));
        assert_eq!(
            invalid,
            Err(AccountError::Invalid(
                "Use the current workspace page.".to_owned()
            ))
        );
        let down = run(port(Rec::down("connection refused")).get_work_context(&work_query()));
        assert_eq!(
            down,
            Err(AccountError::Unavailable("connection refused".to_owned()))
        );
    }

    #[test]
    fn work_context_rejects_malformed_without_fabricating() {
        let bodies = [
            "not json".to_owned(),
            r#"{"status":"ready"}"#.to_owned(),
            WORK_READY_BODY.replace(r#""status":"ready""#, r#""status":"blocked""#),
            WORK_READY_BODY.replace(
                r#""context":{"userId":"user-1","companyId":"co-1","assignmentId":"asg-1","revision":7}"#,
                r#""context":null"#,
            ),
            WORK_READY_BODY.replace(
                r#""revision":7,"context""#,
                r#""revision":7,"problem":{"code":"X","message":"Nope."},"context""#,
            ),
            WORK_READY_BODY.replace(
                r#""assignmentId":"asg-1","revision":7,"context":{"userId":"user-1""#,
                r#""assignmentId":"asg-1","revision":7,"context":{"userId":"user-9""#,
            ),
            WORK_ROLE_BODY.replace(
                r#""requiresWorkspaceSelection":false"#,
                r#""requiresWorkspaceSelection":true"#,
            ),
            WORK_ROLE_BODY.replace(r#""status":"role-required""#, r#""status":"workspace-required""#),
            WORK_READY_BODY.replace(r#""kind":"holding""#, r#""kind":"galaxy""#),
            WORK_READY_BODY.replace(r#""kind":"branch","holdingSlug":"acme""#, r#""kind":"branch""#),
            WORK_READY_BODY.replace(r#","email":"ada@example.test""#, ""),
            WORK_READY_BODY.replace(
                r#""assignments":[{"id":"asg-1""#,
                r#""assignments":[{"id":"asg-1","version":3,"label":"Finance","validUntil":1800000000000,"role":"finance","companyId":"co-1","branchId":"br-1","modules":["finance"],"scopeKind":"branch","scopeNodeId":"br-1"},{"id":"asg-1""#,
            ),
        ];
        for body in bodies {
            let rec = Rec::new(200, &body);
            let got = run(port(rec).get_work_context(&work_query()));
            assert!(
                matches!(got, Err(AccountError::Unavailable(_))),
                "{body}: {got:?}"
            );
        }
    }

    #[test]
    fn work_context_same_query_reused_verbatim_on_retry() {
        let rec = Rec::new(200, WORK_READY_BODY);
        let p = port(rec.clone());
        let first = run(p.get_work_context(&work_query()));
        let second = run(p.get_work_context(&work_query()));
        assert_eq!(first, second);
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].url, calls[1].url);
        assert_eq!(calls[0].headers, calls[1].headers);
    }

    #[test]
    fn work_context_rejects_stale_company_and_from_responses() {
        let bodies = [
            WORK_READY_BODY.replace(r#""companyId":"co-1""#, r#""companyId":"co-2""#),
            WORK_READY_BODY.replace(
                r#""context":{"userId":"user-1","companyId":"co-1""#,
                r#""context":{"userId":"user-1","companyId":"co-2""#,
            ),
            WORK_READY_BODY.replace(
                r#""current":{"kind":"branch","holdingSlug":"acme","companyId":"co-1""#,
                r#""current":{"kind":"branch","holdingSlug":"acme","companyId":"co-2""#,
            ),
            WORK_READY_BODY.replace(
                r#""from":"/holdings/acme/front""#,
                r#""from":"/holdings/acme/other""#,
            ),
            WORK_ROLE_BODY.replace(
                r#""current":{"kind":"holding","holdingSlug":"acme","companyId":"co-1""#,
                r#""current":{"kind":"holding","holdingSlug":"acme","companyId":"co-2""#,
            ),
        ];
        for body in &bodies {
            let rec = Rec::new(200, body);
            let got = run(port(rec).get_work_context(&work_query()));
            assert!(
                matches!(got, Err(AccountError::Unavailable(_))),
                "{body}: {got:?}"
            );
        }
    }

    #[test]
    fn work_context_accepts_query_fragment_echo_and_platform_with_company() {
        let echo = WORK_READY_BODY.replace(
            r#""from":"/holdings/acme/front""#,
            r#""from":"/holdings/acme/front?x=1#top""#,
        );
        let query = WorkContextQuery {
            from: "/holdings/acme/front?x=1#top".to_owned(),
            company_id: Some("co-1".to_owned()),
        };
        let got = run(port(Rec::new(200, &echo)).get_work_context(&query))
            .expect("query fragment echo accepts");
        assert_eq!(got.from, "/holdings/acme/front?x=1#top");
        assert_eq!(got.status, "ready");
        let got = run(port(Rec::new(200, WORK_READY_BODY)).get_work_context(&query))
            .expect("path only pin accepts");
        assert_eq!(got.from, "/holdings/acme/front");
        let stale_path = echo.replace(
            r#""from":"/holdings/acme/front?x=1#top""#,
            r#""from":"/holdings/acme/other?x=1#top""#,
        );
        let got = run(port(Rec::new(200, &stale_path)).get_work_context(&query));
        assert!(matches!(got, Err(AccountError::Unavailable(_))));
        let query = WorkContextQuery {
            from: "/platform/manage".to_owned(),
            company_id: Some("co-1".to_owned()),
        };
        let got = run(port(Rec::new(200, WORK_PLATFORM_BODY)).get_work_context(&query))
            .expect("platform ready with company accepts");
        assert_eq!(got.current, Some(WorkCurrent::Platform));
        assert_eq!(
            got.context.as_ref().map(|reference| reference.company_id.as_str()),
            Some("platform")
        );
        let stale_context = WORK_PLATFORM_BODY.replace(
            r#""companyId":"platform""#,
            r#""companyId":"co-2""#,
        );
        let got = run(port(Rec::new(200, &stale_context)).get_work_context(&query));
        assert!(matches!(got, Err(AccountError::Unavailable(_))));
        let requested_context = WORK_PLATFORM_BODY.replace(
            r#""companyId":"platform""#,
            r#""companyId":"co-1""#,
        );
        let got = run(port(Rec::new(200, &requested_context)).get_work_context(&query));
        assert!(matches!(got, Err(AccountError::Unavailable(_))));
        let on_holdings = WORK_PLATFORM_BODY.replace(
            r#""from":"/platform/manage""#,
            r#""from":"/holdings/acme/front""#,
        );
        let got = run(port(Rec::new(200, &on_holdings)).get_work_context(&work_query()));
        assert!(matches!(got, Err(AccountError::Unavailable(_))));
        let on_holdings_requested = on_holdings.replace(
            r#""companyId":"platform""#,
            r#""companyId":"co-1""#,
        );
        let got =
            run(port(Rec::new(200, &on_holdings_requested)).get_work_context(&work_query()));
        assert!(matches!(got, Err(AccountError::Unavailable(_))));
        let forbidden = WORK_PLATFORM_BODY
            .replace(r#""status":"ready""#, r#""status":"forbidden""#)
            .replace(r#""sameWorkspace":true"#, r#""sameWorkspace":false"#)
            .replace(r#""canUseWorkspace":true"#, r#""canUseWorkspace":false"#)
            .replace(
                r#""requiresWorkspaceSelection":false"#,
                r#""requiresWorkspaceSelection":true"#,
            )
            .replace(
                r#""context":{"userId":"user-1","companyId":"platform","assignmentId":"pa-1","revision":0}"#,
                r#""problem":{"code":"FORBIDDEN","message":"Your account cannot open this workspace."},"context":null"#,
            )
            .replace(r#""assignmentId":"pa-1""#, r#""assignmentId":null"#);
        let got = run(port(Rec::new(200, &forbidden)).get_work_context(&query))
            .expect("platform forbidden without context accepts");
        assert_eq!(got.status, "forbidden");
        assert_eq!(got.current, Some(WorkCurrent::Platform));
        assert!(got.context.is_none());
    }

    fn grant_input() -> DirectoryGrantInput {
        DirectoryGrantInput {
            person_id: "person-1".to_owned(),
            role: "employee".to_owned(),
            scope: "branch".to_owned(),
            expires_at: "2027-01-15".to_owned(),
            key: key(),
        }
    }

    #[test]
    fn grant_posts_exact_route_body_and_key() {
        let body = r#"{"data":{"id":"asg-9","message":"Role granted."}}"#;
        let rec = Rec::new(200, body);
        let p = invite_port(rec.clone());
        let got = run(p.grant_directory_access(&grant_input(), false)).expect("grant");
        assert_eq!(got.message.as_deref(), Some("Role granted."));
        assert_eq!(got.id.as_deref(), Some("asg-9"));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/holdings/acme/people/directory/person-1/grant"
        );
        assert!(calls[0]
            .headers
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == &key()));
        let sent: Value = serde_json::from_str(&calls[0].body).expect("body json");
        assert_eq!(sent["role"], "employee");
        assert_eq!(sent["scope"], "branch");
        assert_eq!(sent["expiresAt"], "2027-01-15");
    }

    #[test]
    fn invite_posts_invite_route_and_parses_token() {
        let body = r#"{"data":{"id":"inv-1","token":"tok-1","reviewId":"rev-1","deliveryState":"awaiting_approval","message":"Invitation prepared.","expiresAt":1800000000000}}"#;
        let rec = Rec::new(200, body);
        let p = invite_port(rec.clone());
        let got = run(p.grant_directory_access(&grant_input(), true)).expect("invite");
        assert_eq!(got.token.as_deref(), Some("tok-1"));
        assert_eq!(got.message.as_deref(), Some("Invitation prepared."));
        let calls = rec.calls();
        assert!(calls[0].url.ends_with("/people/directory/person-1/invite"));
    }

    #[test]
    fn grant_rejects_bad_role_scope_date_and_it_admin_branch_without_transport() {
        let rec = Rec::new(200, "{}");
        let p = invite_port(rec.clone());
        let mut bad_role = grant_input();
        bad_role.role = "superuser".to_owned();
        assert!(matches!(
            run(p.grant_directory_access(&bad_role, false)),
            Err(AccountError::Invalid(_))
        ));
        let mut bad_scope = grant_input();
        bad_scope.scope = "world".to_owned();
        assert!(matches!(
            run(p.grant_directory_access(&bad_scope, false)),
            Err(AccountError::Invalid(_))
        ));
        let mut bad_date = grant_input();
        bad_date.expires_at = "2027-02-30".to_owned();
        assert!(matches!(
            run(p.grant_directory_access(&bad_date, false)),
            Err(AccountError::Invalid(_))
        ));
        let mut it_branch = grant_input();
        it_branch.role = "it_admin".to_owned();
        assert!(matches!(
            run(p.grant_directory_access(&it_branch, false)),
            Err(AccountError::Invalid(_))
        ));
        let mut bad_key = grant_input();
        bad_key.key = "short".to_owned();
        assert!(matches!(
            run(p.grant_directory_access(&bad_key, false)),
            Err(AccountError::Invalid(_))
        ));
        assert_eq!(rec.calls().len(), 0);
    }

    #[test]
    fn revoke_assignment_posts_assignment_id() {
        let rec = Rec::new(200, r#"{"data":{"id":"asg-1"}}"#);
        let p = invite_port(rec.clone());
        let input = DirectoryRevokeInput {
            person_id: "person-1".to_owned(),
            assignment_id: "asg-1".to_owned(),
            key: key(),
        };
        let got = run(p.revoke_directory_assignment(&input)).expect("revoke");
        assert_eq!(got.id.as_deref(), Some("asg-1"));
        let calls = rec.calls();
        assert!(calls[0].url.ends_with("/people/directory/person-1/revoke"));
        let sent: Value = serde_json::from_str(&calls[0].body).expect("body json");
        assert_eq!(sent["assignmentId"], "asg-1");
    }

    #[test]
    fn invitation_retry_and_revoke_post_empty_body() {
        let rec = Rec::new(200, r#"{"data":{"id":"inv-1","status":"queued"}}"#);
        let p = invite_port(rec.clone());
        let retry = InvitationActionInput {
            person_id: "person-1".to_owned(),
            invitation_id: "inv-1".to_owned(),
            retry: true,
            key: key(),
        };
        let got = run(p.invitation_action(&retry)).expect("retry");
        assert_eq!(got.id.as_deref(), Some("inv-1"));
        let calls = rec.calls();
        assert!(calls[0]
            .url
            .ends_with("/people/directory/person-1/invitations/inv-1/retry"));
        assert_eq!(calls[0].body, "{}");
        let rec2 = Rec::new(200, r#"{"data":{"id":"inv-1","status":"revoked"}}"#);
        let p2 = invite_port(rec2.clone());
        let revoke = InvitationActionInput {
            retry: false,
            ..retry.clone()
        };
        run(p2.invitation_action(&revoke)).expect("revoke invitation");
        assert!(rec2.calls()[0].url.ends_with("/invitations/inv-1/revoke"));
    }

    #[test]
    fn invitation_action_rejects_wrong_or_partial_receipt() {
        let retry = InvitationActionInput {
            person_id: "person-1".to_owned(),
            invitation_id: "inv-1".to_owned(),
            retry: true,
            key: key(),
        };
        for body in [
            "{\"data\":{}}",
            "{\"data\":{\"id\":\"inv-2\",\"status\":\"queued\"}}",
            "{\"data\":{\"id\":\"inv-1\"}}",
            "{\"data\":{\"id\":\"inv-1\",\"status\":\"revoked\"}}",
            "{\"data\":{\"id\":\"inv-1\",\"status\":\"queued\",\"extra\":true}}",
        ] {
            let p = invite_port(Rec::new(200, body));
            assert_eq!(
                run(p.invitation_action(&retry)),
                Err(AccountError::Unavailable(
                    "malformed invitation result in Account response".to_owned()
                )),
                "{body}"
            );
        }
        let revoke = InvitationActionInput {
            retry: false,
            ..retry
        };
        let p = invite_port(Rec::new(
            200,
            "{\"data\":{\"id\":\"inv-1\",\"status\":\"queued\"}}",
        ));
        assert_eq!(
            run(p.invitation_action(&revoke)),
            Err(AccountError::Unavailable(
                "malformed invitation result in Account response".to_owned()
            ))
        );
    }

    #[test]
    fn company_revoke_posts_beta_route_and_preserves_denied() {
        let rec = Rec::new(200, r#"{"data":{"id":"user-2"}}"#);
        let p = invite_port(rec.clone());
        let input = CompanyRevokeInput {
            user_id: "user-2".to_owned(),
            key: key(),
        };
        let got = run(p.revoke_company_access(&input)).expect("beta revoke");
        assert_eq!(got.id.as_deref(), Some("user-2"));
        let calls = rec.calls();
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/holdings/acme/beta/revoke"
        );
        let sent: Value = serde_json::from_str(&calls[0].body).expect("body json");
        assert_eq!(sent["userId"], "user-2");
        let denied = Rec::new(422, r#"{"error":{"code":"SELF_REVOKE","message":"You cannot revoke yourself."}}"#);
        let p2 = invite_port(denied);
        assert!(matches!(
            run(p2.revoke_company_access(&input)),
            Err(AccountError::Invalid(_)) | Err(AccountError::Unavailable(_))
        ));
    }

    #[test]
    fn access_actions_require_holding_without_transport() {
        let rec = Rec::new(200, "{}");
        let p = port(rec.clone());
        assert!(matches!(
            run(p.grant_directory_access(&grant_input(), false)),
            Err(AccountError::Invalid(_))
        ));
        assert_eq!(rec.calls().len(), 0);
    }

    #[test]
    fn switcher_pins_requested_workspace_and_rejects_roles_without_workspace() {
        fn workspace_row(key: &str) -> String {
            format!(
                r#"{{"key":"{key}","label":"{key}","kind":"work","holding":"Acme","company":"Acme Co","workspace":"Acme Co","branch":null,"scope":{{}},"productId":"sales","companyId":"co-1","target":"/holdings/acme/sales"}}"#
            )
        }
        let role = r#"{"id":"role-1","label":"Operator","version":2,"selected":false}"#;
        let pinned = format!(
            r#"{{"data":{{"user":{{"id":"user-1","name":"Nia","email":"nia@example.test"}},"workspaces":[{0},{1}],"workspace":{2},"roles":[{3}],"revision":3,"provider":null}}}}"#,
            workspace_row("key-a"),
            workspace_row("key-b"),
            workspace_row("key-b"),
            role
        );
        let pinned_port = port(Rec::new(200, &pinned));
        let accepted = run(pinned_port.get_switcher_context(Some("key-b")))
            .expect("matching workspace");
        assert_eq!(accepted.workspace.expect("selected").key, "key-b");
        assert!(matches!(
            run(pinned_port.get_switcher_context(Some("key-a"))),
            Err(AccountError::Unavailable(_))
        ));
        let stale = format!(
            r#"{{"data":{{"user":{{"id":"user-1","name":"Nia","email":"nia@example.test"}},"workspaces":[{0}],"workspace":null,"roles":[],"revision":0,"provider":null}}}}"#,
            workspace_row("key-a")
        );
        let stale_port = port(Rec::new(200, &stale));
        let cleared = run(stale_port.get_switcher_context(Some("key-gone")))
            .expect("stale workspace clears");
        assert!(cleared.workspace.is_none());
        let orphan_roles = format!(
            r#"{{"data":{{"user":{{"id":"user-1","name":"Nia","email":"nia@example.test"}},"workspaces":[{0}],"workspace":null,"roles":[{1}],"revision":3,"provider":null}}}}"#,
            workspace_row("key-a"),
            role
        );
        let orphan_port = port(Rec::new(200, &orphan_roles));
        assert!(matches!(
            run(orphan_port.get_switcher_context(Some("key-a"))),
            Err(AccountError::Unavailable(_))
        ));
        let unlisted = format!(
            r#"{{"data":{{"user":{{"id":"user-1","name":"Nia","email":"nia@example.test"}},"workspaces":[{0}],"workspace":{1},"roles":[{2}],"revision":3,"provider":null}}}}"#,
            workspace_row("key-a"),
            workspace_row("key-b"),
            role
        );
        let unlisted_port = port(Rec::new(200, &unlisted));
        assert!(matches!(
            run(unlisted_port.get_switcher_context(Some("key-b"))),
            Err(AccountError::Unavailable(_))
        ));
    }

    #[test]
    fn my_access_rejects_unbound_duplicate_and_misscoped_decisions() {
        let decision = r#"{"result":"allowed","permission":"finance.read","role":"finance","revision":3,"assignmentId":"assignment-1","scope":"company","reasons":["Granted."],"conditions":[]}"#;
        let body = |id: &str, holding: &str, decisions: &str| {
            format!(
                r#"{{"data":{{"assignments":[{{"id":"{id}","company":"Acme","role":"Finance","scope":"Company","expiresAt":1800000000000,"active":true,"identity":"local","holdingId":"{holding}","companyId":"company-1","decisions":[{decisions}]}}],"context":{{"userId":"user-1"}}}}}}"#
            )
        };
        let holding_port = |rec: Rec| {
            HttpAccountPort::with_holding(
                "https://account.example.test",
                vec![("cookie".to_owned(), "session=abc".to_owned())],
                rec,
                "acme",
            )
        };
        let ok_rec = Rec::new(200, &body("assignment-1", "holding-1", decision));
        let ok = run(holding_port(ok_rec.clone()).list_assignments());
        assert_eq!(ok.is_ok(), true);
        let ok = ok.expect("bound decisions");
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].decisions.len(), 1);
        assert_eq!(ok[0].decisions[0].permission, "finance.read");
        assert_eq!(ok[0].holding_id.as_deref(), Some("holding-1"));
        assert!(ok_rec.calls()[0]
            .url
            .ends_with("/api/v1/holdings/acme/iam/my-access"));
        let unbound = decision.replace("assignment-1", "assignment-9");
        let missing = decision.replace(r#""assignmentId":"assignment-1","#, "");
        let granted = decision.replace(r#""result":"allowed""#, r#""result":"granted""#);
        let cases = [
            body("assignment-1", "holding-1", &unbound),
            body("assignment-1", "holding-1", &missing),
            body(
                "assignment-1",
                "holding-1",
                &format!("{decision},{decision}"),
            ),
            body("assignment-1", "holding-1", &granted),
            body("assignment-1", "holding 1", decision),
            body("assignment/1", "holding-1", decision),
        ];
        for case in &cases {
            let rec = Rec::new(200, case);
            assert_eq!(
                run(holding_port(rec.clone()).list_assignments()),
                Err(AccountError::Unavailable(
                    "malformed assignments in Account response".to_owned()
                )),
                "{case}"
            );
            assert_eq!(rec.calls().len(), 1, "{case}");
        }
    }

    fn onboarding_input() -> OnboardingInput {
        OnboardingInput {
            company_name: " Acme Company ".to_owned(),
            branch_name: " Main ".to_owned(),
            slug: "acme".to_owned(),
        }
    }

    #[test]
    fn onboarding_view_reads_exact_envelope_and_slot() {
        let rec = Rec::new(
            200,
            "{\"data\":{\"enabled\":true,\"slot\":{\"slug\":\"acme\",\"company_name\":\"Acme Company\",\"branch_name\":\"Main\",\"state\":\"provisioning\"}},\"context\":{\"userId\":\"user-1\"}}",
        );
        let p = port(rec.clone());
        assert_eq!(
            run(p.get_onboarding()),
            Ok(OnboardingView {
                enabled: true,
                slot: Some(OnboardingSlot {
                    state: "provisioning".to_owned(),
                    slug: "acme".to_owned(),
                    company_name: "Acme Company".to_owned(),
                    branch_name: "Main".to_owned(),
                }),
            })
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "GET");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/onboarding"
        );
        assert_eq!(header(&calls[0].headers, "x-erpx-context-company"), None);
    }

    #[test]
    fn onboarding_view_accepts_closed_without_slot() {
        let rec = Rec::new(
            200,
            "{\"data\":{\"enabled\":false,\"slot\":null},\"context\":{\"userId\":\"user-1\"}}",
        );
        let p = port(rec.clone());
        assert_eq!(
            run(p.get_onboarding()),
            Ok(OnboardingView {
                enabled: false,
                slot: None,
            })
        );
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn onboarding_view_rejects_malformed_slots_and_extra_fields() {
        let slot = "{\"slug\":\"acme\",\"company_name\":\"Acme Company\",\"branch_name\":\"Main\",\"state\":\"provisioning\"}";
        let cases = [
            format!("{{\"data\":{{\"enabled\":true,\"slot\":{slot},\"extra\":1}},\"context\":{{}}}}"),
            format!(
                "{{\"data\":{{\"enabled\":\"true\",\"slot\":{slot}}},\"context\":{{}}}}"
            ),
            format!(
                "{{\"data\":{{\"enabled\":true,\"slot\":{}}},\"context\":{{}}}}",
                slot.replace(",\"state\":\"provisioning\"", "")
            ),
            format!(
                "{{\"data\":{{\"enabled\":true,\"slot\":{}}},\"context\":{{}}}}",
                slot.replace("provisioning", "done")
            ),
            format!(
                "{{\"data\":{{\"enabled\":true,\"slot\":{}}},\"context\":{{}}}}",
                slot.replace("\"slug\":\"acme\"", "\"slug\":\"Acme\"")
            ),
            format!(
                "{{\"data\":{{\"enabled\":true,\"slot\":{}}},\"context\":{{}}}}",
                slot.replace("Acme Company", " ")
            ),
            format!(
                "{{\"data\":{{\"enabled\":true,\"slot\":{}}},\"context\":{{}}}}",
                slot.replace("\"state\"", "\"holdingId\":\"holding-1\",\"state\"")
            ),
        ];
        for case in &cases {
            let rec = Rec::new(200, case);
            let p = port(rec.clone());
            assert_eq!(
                run(p.get_onboarding()),
                Err(AccountError::Unavailable(
                    "malformed onboarding in Account response".to_owned()
                )),
                "{case}"
            );
            assert_eq!(rec.calls().len(), 1, "{case}");
        }
    }

    #[test]
    fn onboarding_submit_posts_exact_body_and_returns_safe_href() {
        let rec = Rec::new(
            200,
            "{\"data\":{\"state\":\"active\",\"href\":\"/holdings/acme/home\"},\"context\":{\"userId\":\"user-1\"}}",
        );
        let p = port(rec.clone());
        assert_eq!(
            run(p.submit_onboarding(&onboarding_input())),
            Ok(Some("/holdings/acme/home".to_owned()))
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://account.example.test/api/v1/onboarding"
        );
        let body: Value = serde_json::from_str(&calls[0].body).expect("json body");
        assert_eq!(
            body,
            serde_json::json!({"companyName": "Acme Company", "branchName": "Main", "slug": "acme"})
        );
        assert_eq!(
            header(&calls[0].headers, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(header(&calls[0].headers, "idempotency-key"), None);
        assert_eq!(header(&calls[0].headers, "x-erpx-context-company"), None);
    }

    #[test]
    fn onboarding_submit_waitlist_returns_none() {
        let rec = Rec::new(
            200,
            "{\"data\":{\"state\":\"waitlisted\",\"href\":null},\"context\":{\"userId\":\"user-1\"}}",
        );
        let p = port(rec.clone());
        assert_eq!(run(p.submit_onboarding(&onboarding_input())), Ok(None));
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn onboarding_submit_rejects_unsafe_or_mismatched_href() {
        let cases = [
            "{\"data\":{\"state\":\"active\",\"href\":\"https://evil.example.test/holdings/acme/home\"},\"context\":{}}",
            "{\"data\":{\"state\":\"active\",\"href\":\"/holdings/other/home\"},\"context\":{}}",
            "{\"data\":{\"state\":\"active\",\"href\":\"//evil.example.test/holdings/acme/home\"},\"context\":{}}",
            "{\"data\":{\"state\":\"active\",\"href\":null},\"context\":{}}",
            "{\"data\":{\"state\":\"waitlisted\",\"href\":\"/holdings/acme/home\"},\"context\":{}}",
            "{\"data\":{\"state\":\"provisioning\",\"href\":null},\"context\":{}}",
            "{\"data\":{\"state\":\"active\",\"href\":\"/holdings/acme/home\",\"extra\":1},\"context\":{}}",
        ];
        for case in cases {
            let rec = Rec::new(200, case);
            let p = port(rec.clone());
            assert_eq!(
                run(p.submit_onboarding(&onboarding_input())),
                Err(AccountError::Unavailable(
                    "malformed onboarding in Account response".to_owned()
                )),
                "{case}"
            );
            assert_eq!(rec.calls().len(), 1, "{case}");
        }
    }

    #[test]
    fn onboarding_submit_rejects_invalid_input_before_wire() {
        let cases = [
            OnboardingInput {
                slug: "Acme".to_owned(),
                ..onboarding_input()
            },
            OnboardingInput {
                slug: "ab".to_owned(),
                ..onboarding_input()
            },
            OnboardingInput {
                slug: "acme corp".to_owned(),
                ..onboarding_input()
            },
            OnboardingInput {
                company_name: " A ".to_owned(),
                ..onboarding_input()
            },
            OnboardingInput {
                branch_name: "Ma\u{0007}in".to_owned(),
                ..onboarding_input()
            },
        ];
        for case in &cases {
            let rec = Rec::new(200, "{}");
            let p = port(rec.clone());
            assert_eq!(
                run(p.submit_onboarding(case)),
                Err(AccountError::Invalid(
                    "Provide a company name, branch name and company URL.".to_owned()
                ))
            );
            assert!(rec.calls().is_empty());
        }
    }

    #[test]
    fn onboarding_unverified_identity_is_unauthorized_without_retry() {
        let body = "{\"error\":{\"code\":\"VERIFY_EMAIL\",\"message\":\"Verify your email before opening a Company.\"}}";
        let rec = Rec::new(403, body);
        let p = port(rec.clone());
        assert_eq!(
            run(p.submit_onboarding(&onboarding_input())),
            Err(AccountError::Unauthorized)
        );
        assert_eq!(rec.calls().len(), 1);
        let rec = Rec::new(403, body);
        let p = port(rec.clone());
        assert_eq!(run(p.get_onboarding()), Err(AccountError::Unauthorized));
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn access_reviews_parse_overview_and_reject_orphan_items() {
        let data: Value = serde_json::json!({
            "currentUserId": "user-2",
            "evaluatedAt": 1800000000000i64,
            "scopeKind": "holding",
            "permissions": ["iam.read", "iam.review"],
            "accessReviewCampaigns": [{
                "id": "camp-1", "name": "Quarterly access review",
                "due_at": 1800864000000i64, "status": "open", "version": 1,
                "created_by": "user-1", "reason": "Quarterly certification"
            }],
            "accessReviewItems": [{
                "id": "item-1", "campaign_id": "camp-1", "user_id": "user-3",
                "role": "finance", "scope_kind": "holding", "scope_node_id": null,
                "source": "manual", "valid_until": 1800000000000i64,
                "decision": "pending", "decision_reason": null
            }]
        });
        let parsed = access_reviews_of(&data).expect("valid overview");
        assert!(parsed.can_review);
        assert_eq!(parsed.scope_kind, "holding");
        assert_eq!(parsed.person_user_ids, ["user-2"]);
        assert_eq!(parsed.campaigns.len(), 1);
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(parsed.items[0].user_name, None);
        let mut named = data.clone();
        named["users"] = serde_json::json!([{"id": "user-3", "name": "User Three"}]);
        named["personUserIds"] = serde_json::json!(["user-2", "user-9"]);
        let parsed = access_reviews_of(&named).expect("valid overview");
        assert_eq!(parsed.items[0].user_name.as_deref(), Some("User Three"));
        assert_eq!(parsed.person_user_ids, ["user-2", "user-9"]);
        let mut bad_alias = named.clone();
        bad_alias["personUserIds"] = serde_json::json!(["user-9"]);
        assert!(access_reviews_of(&bad_alias).is_none());
        let mut bad_alias = named.clone();
        bad_alias["personUserIds"] = serde_json::json!(["user-2", 3]);
        assert!(access_reviews_of(&bad_alias).is_none());
        let mut branch = data.clone();
        branch["scopeKind"] = Value::String("branch".to_owned());
        let branch = access_reviews_of(&branch).expect("valid overview");
        assert_eq!(branch.scope_kind, "branch");
        assert!(!branch.can_review);
        let mut department = data.clone();
        department["scopeKind"] = Value::String("department".to_owned());
        assert!(!access_reviews_of(&department).expect("valid overview").can_review);
        let mut unscoped = data.clone();
        unscoped
            .as_object_mut()
            .expect("object")
            .remove("scopeKind");
        let unscoped = access_reviews_of(&unscoped).expect("valid overview");
        assert_eq!(unscoped.scope_kind, "");
        assert!(!unscoped.can_review);
        let mut bad_scope = data.clone();
        bad_scope["scopeKind"] = Value::String("company".to_owned());
        assert!(access_reviews_of(&bad_scope).is_none());
        let mut platform_only = data.clone();
        platform_only["permissions"] = serde_json::json!(["platform.iam.review"]);
        assert!(!access_reviews_of(&platform_only).expect("valid overview").can_review);
        let mut platform = data.clone();
        platform["platform"] = Value::Bool(true);
        assert!(!access_reviews_of(&platform).expect("valid overview").can_review);
        let mut orphan = data.clone();
        orphan["accessReviewItems"][0]["campaign_id"] = Value::String("camp-9".to_owned());
        assert!(access_reviews_of(&orphan).is_none());
        let mut duplicate = data.clone();
        duplicate["accessReviewItems"].as_array_mut().expect("array").push(data["accessReviewItems"][0].clone());
        assert!(access_reviews_of(&duplicate).is_none());
    }

    #[test]
    fn access_review_inputs_reject_bad_decision_version_and_reason() {
        let key = "account-access-review-decide:0123456789abcdef0123456789abcdef".to_owned();
        let base = AccessReviewDecisionInput {
            item_id: "item-1".to_owned(),
            expected_campaign_version: 1,
            decision: "keep".to_owned(),
            reason: "Certified against current role.".to_owned(),
            key: key.clone(),
        };
        assert!(checked_access_review_decision(&base).is_ok());
        let mut bad = base.clone();
        bad.decision = "approve".to_owned();
        assert!(checked_access_review_decision(&bad).is_err());
        let mut bad = base.clone();
        bad.expected_campaign_version = 0;
        assert!(checked_access_review_decision(&bad).is_err());
        let mut bad = base;
        bad.reason = "no".to_owned();
        assert!(checked_access_review_decision(&bad).is_err());
    }

    #[test]
    fn onboarding_submit_does_not_retry_transport_failure() {
        let rec = Rec::down("connection refused");
        let p = port(rec.clone());
        assert_eq!(
            run(p.submit_onboarding(&onboarding_input())),
            Err(AccountError::Unavailable("connection refused".to_owned()))
        );
        assert_eq!(rec.calls().len(), 1);
    }
}

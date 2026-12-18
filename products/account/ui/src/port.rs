use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{error_message, escape};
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

    fn inspect_invitation<'a>(&'a self, token: &'a str) -> Fut<'a, Invitation>;

    fn accept_invitation<'a>(&'a self, _token: &'a str, _password: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account invitation activation is unavailable in this port.".to_owned(),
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

    fn enroll_mfa<'a>(&'a self) -> Fut<'a, MfaEnrollment> {
        let _ = self;
        Box::pin(async move {
            Err(AccountError::Unavailable(
                "Account authenticator enrollment is unavailable in this port.".to_owned(),
            ))
        })
    }

    fn verify_mfa<'a>(&'a self, _code: &'a str) -> Fut<'a, MfaVerified> {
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

    fn initialize_device_accounts<'a>(&'a self, _revision: Option<i64>) -> Fut<'a, DeviceAccounts> {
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

const CTX_HEADERS: [&str; 7] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-user",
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
        if !out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        out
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

    fn patch(&self, suffix: &str, body: &str) -> Result<TransportResponse, AccountError> {
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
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
        let reply = self.patch("/api/v1/account/profile", &body.to_string())?;
        let data = data_of(&reply.body)?;
        profile_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed profile in Account response".into())
        })
    }

    fn fetch_security(&self) -> Result<Security, AccountError> {
        let reply = self.get("/api/v1/account/security")?;
        let data = data_of(&reply.body)?;
        security_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed security in Account response".into())
        })
    }

    fn fetch_accept(&self, token: &str, password: &str) -> Result<(), AccountError> {
        checked_token(token)?;
        if password.is_empty() || password.chars().count() > 128 {
            return Err(AccountError::Invalid(
                "Use a password of 1 to 128 characters.".into(),
            ));
        }
        let body = serde_json::json!({ "token": token, "password": password }).to_string();
        let reply = self.post("/api/v1/account-invitations", &[], &body)?;
        let data = data_of(&reply.body)?;
        if data.get("activated") != Some(&Value::Bool(true)) {
            return Err(AccountError::Unavailable(
                "malformed activation in Account response".into(),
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

    fn fetch_enroll_mfa(&self) -> Result<MfaEnrollment, AccountError> {
        let reply = self.post("/api/v1/account/iam/mfa/enroll", &[], "{}")?;
        let data = data_of(&reply.body)?;
        enrollment_of(&data).ok_or_else(|| {
            AccountError::Unavailable(
                "malformed authenticator enrollment in Account response".into(),
            )
        })
    }

    fn fetch_verify_mfa(&self, code: &str) -> Result<MfaVerified, AccountError> {
        if !valid_code(code) {
            return Err(AccountError::Invalid(
                "Enter a six-digit authenticator code.".into(),
            ));
        }
        let body = serde_json::json!({ "code": code }).to_string();
        let reply = self.post("/api/v1/account/iam/mfa/verify", &[], &body)?;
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
        revision: Option<i64>,
    ) -> Result<DeviceAccounts, AccountError> {
        if revision.is_some_and(|value| !valid_device_revision(value)) {
            return Err(AccountError::Invalid(
                "Review your current saved accounts.".into(),
            ));
        }
        let body = match revision {
            Some(value) => serde_json::json!({ "revision": value }).to_string(),
            None => "{}".to_owned(),
        };
        let reply = self.post("/api/v1/account/device-accounts/initialize", &[], &body)?;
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
        let body = serde_json::json!({
            "handle": input.handle,
            "revision": input.revision,
        });
        let reply = self.post(
            "/api/v1/account/device-accounts/active",
            &[],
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
        switcher_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed role context in Account response".into())
        })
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
            .filter(|slug| valid_slug(slug))
            .ok_or_else(|| AccountError::Invalid("Open a workspace to view your access.".into()))?;
        let suffix = format!("/api/v1/holdings/{}/iam/my-access", escape(slug));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        assignments_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed assignments in Account response".into())
        })
    }

    fn fetch_assignment(&self, id: &str) -> Result<Option<Assignment>, AccountError> {
        if !valid_assignment_id(id) {
            return Err(AccountError::Invalid("Select a current assignment.".into()));
        }
        let rows = self.fetch_assignments()?;
        Ok(rows.into_iter().find(|row| row.id == id))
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
            .filter(|slug| valid_slug(slug))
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

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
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

fn checked_session_revoke(input: &SessionRevoke) -> Result<(), AccountError> {
    if erpx_client::wire::valid_command_key(&input.key) {
        Ok(())
    } else {
        Err(AccountError::Invalid("Review your sign-in request.".into()))
    }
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
    row.get(key)?.as_str().map(str::to_owned)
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

fn decision_of(row: &Value) -> Option<Decision> {
    Some(Decision {
        permission: non_empty_of(row, "permission")?,
        result: non_empty_of(row, "result")?,
        reasons: strings_of(row, "reasons")?,
        conditions: strings_of(row, "conditions")?,
    })
}

fn assignment_of(row: &Value) -> Option<Assignment> {
    let rows = row.get("decisions")?.as_array()?;
    let mut decisions = Vec::with_capacity(rows.len());
    for decision in rows {
        decisions.push(decision_of(decision)?);
    }
    Some(Assignment {
        id: non_empty_of(row, "id")?,
        company: non_empty_of(row, "company")?,
        role: non_empty_of(row, "role")?,
        scope: non_empty_of(row, "scope")?,
        expires_at: count_of(row, "expiresAt")?,
        active: row.get("active")?.as_bool()?,
        identity: non_empty_of(row, "identity")?,
        decisions,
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
    let root: Value =
        serde_json::from_str(body).map_err(|error| AccountError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| AccountError::Unavailable("missing data envelope".into()))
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

    fn inspect_invitation<'a>(&'a self, token: &'a str) -> Fut<'a, Invitation> {
        Box::pin(async move { self.fetch_invitation(token) })
    }

    fn accept_invitation<'a>(&'a self, token: &'a str, password: &'a str) -> Fut<'a, ()> {
        Box::pin(async move { self.fetch_accept(token, password) })
    }

    fn revoke_security<'a>(&'a self, input: &'a RevokeInput) -> Fut<'a, Revoked> {
        Box::pin(async move { self.fetch_revoke(input) })
    }

    fn enroll_mfa<'a>(&'a self) -> Fut<'a, MfaEnrollment> {
        Box::pin(async move { self.fetch_enroll_mfa() })
    }

    fn verify_mfa<'a>(&'a self, code: &'a str) -> Fut<'a, MfaVerified> {
        Box::pin(async move { self.fetch_verify_mfa(code) })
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

    fn initialize_device_accounts<'a>(&'a self, revision: Option<i64>) -> Fut<'a, DeviceAccounts> {
        Box::pin(async move { self.fetch_initialize_devices(revision) })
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

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async move { self.fetch_assignment(id) })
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
}

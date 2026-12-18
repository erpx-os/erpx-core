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

    fn get_switcher_context<'a>(
        &'a self,
        _workspace: Option<&'a str>,
    ) -> Fut<'a, SwitcherContext> {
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

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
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
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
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
        revoked_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed revoke in Account response".into())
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
                    return Err(AccountError::Invalid(
                        "Select a current workspace.".into(),
                    ));
                }
                format!(
                    "/api/v1/account/switcher-context?workspace={}",
                    escape(key)
                )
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
        let slug = self.holding.as_deref().filter(|slug| valid_slug(slug)).ok_or_else(|| {
            AccountError::Invalid("Open a workspace to view your access.".into())
        })?;
        let suffix = format!("/api/v1/holdings/{}/iam/my-access", escape(slug));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        assignments_of(&data).ok_or_else(|| {
            AccountError::Unavailable("malformed assignments in Account response".into())
        })
    }

    fn fetch_assignment(&self, id: &str) -> Result<Option<Assignment>, AccountError> {
        if !valid_assignment_id(id) {
            return Err(AccountError::Invalid(
                "Select a current assignment.".into(),
            ));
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
    let text_ok = |value: &str, max: usize| {
        (1..=max).contains(&value.encode_utf16().count())
    };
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
    if !version_ok
        || !pins_ok
        || !erpx_client::wire::valid_command_key(&input.key)
    {
        return Err(invalid());
    }
    Ok(())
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

    fn get_switcher_context<'a>(
        &'a self,
        workspace: Option<&'a str>,
    ) -> Fut<'a, SwitcherContext> {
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
}

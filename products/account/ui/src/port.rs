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
}

impl<T: Transport> HttpAccountPort<T> {
    pub fn new(base_url: impl Into<String>, headers: Vec<(String, String)>, transport: T) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            headers,
            transport,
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

    fn fetch_profile(&self) -> Result<Profile, AccountError> {
        let reply = self.get("/api/v1/account/profile")?;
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
}

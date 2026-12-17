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
    pub read: bool,
    pub manage: bool,
    pub role: Option<String>,
}

impl Access {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn can_manage(&self) -> bool {
        self.manage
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
}

impl RecordDetail {
    pub fn id(&self) -> &str {
        match self {
            Self::Invocation(row) => &row.id,
            Self::Session(row) => &row.id,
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

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            self.capture_access(&reply.body);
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

    fn capture_access(&self, body: &str) {
        if let Some(access) = access_of_body(body) {
            if let Ok(mut slot) = self.seen.lock() {
                *slot = Some(access);
            }
        }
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
            workspace_of(&data)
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
            self.capture_access(&reply.body);
            let data = data_of(&reply.body)?;
            session_change_of(&data, id, action, expected_version)
        })
    }
}

fn access_of_body(body: &str) -> Option<Access> {
    let root: Value = serde_json::from_str(body).ok()?;
    let context = root.get("context")?;
    let permissions = context.get("permissions")?.as_array()?;
    let has = |name: &str| permissions.iter().any(|item| item.as_str() == Some(name));
    Some(Access {
        read: has("records.read"),
        manage: has("ai.manage"),
        role: req_text(context, "role", 200).filter(|value| !value.is_empty()),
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

fn workspace_of(data: &Value) -> Result<EvidenceWorkspace, AdminError> {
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
    Ok(EvidenceWorkspace {
        now,
        invocations,
        sessions,
    })
}

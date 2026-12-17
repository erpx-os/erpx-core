use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse, new_intent_nonce};
use erpx_client::wire::{
    command_key, error_code, error_fields, error_message, escape, valid_command_key,
};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalRecord {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub description: String,
    pub classification: String,
    pub jurisdiction: String,
    pub priority: String,
    pub due_date: String,
    pub owner_id: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordPage {
    pub items: Vec<LegalRecord>,
    pub total: i64,
    pub page: i64,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalDetail {
    pub record: LegalRecord,
    pub doc_count: usize,
    pub event_count: usize,
    pub comment_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordFacts {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub can_edit: bool,
    pub can_hold: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitionReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub owner_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub target_id: String,
    pub relation: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub document_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub hold_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegalError {
    Unauthorized,
    Forbidden,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for LegalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LegalError::Unauthorized => write!(f, "unauthorized"),
            LegalError::Forbidden => write!(f, "access denied"),
            LegalError::NotFound => write!(f, "not found"),
            LegalError::Unavailable(message) => write!(f, "unavailable: {message}"),
            LegalError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for LegalError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, LegalError>> + Send + 'a>>;

pub const KINDS: [&str; 12] = [
    "request",
    "matter",
    "contract",
    "obligation",
    "compliance",
    "license",
    "corporate",
    "ip",
    "privacy",
    "counsel",
    "template",
    "rule",
];

pub fn valid_kind(kind: &str) -> bool {
    KINDS.contains(&kind)
}

pub const CONTRACT_FILTERS: [(&str, &str); 4] = [
    ("", "All contracts"),
    ("active", "Active — renewal watch"),
    ("expired", "Expired"),
    ("terminated", "Terminated"),
];

pub fn filter_state(filter: &str) -> Option<&'static str> {
    match filter {
        "" => Some(""),
        "active" => Some("active"),
        "expired" => Some("expired"),
        "terminated" => Some("terminated"),
        _ => None,
    }
}

const TRANSITIONS: [(&str, &[&str]); 11] = [
    ("draft", &["review", "cancelled"]),
    ("review", &["draft", "approval", "rejected"]),
    ("approval", &["draft", "approved", "rejected"]),
    ("approved", &["active", "draft"]),
    ("active", &["completed", "closed", "expired", "terminated"]),
    ("completed", &["active", "archived"]),
    ("closed", &["active", "archived"]),
    ("expired", &["draft", "archived"]),
    ("terminated", &["archived"]),
    ("rejected", &["draft", "archived"]),
    ("cancelled", &["draft", "archived"]),
];

pub fn next_states(kind: &str, state: &str) -> Vec<&'static str> {
    if kind == "contract" {
        match state {
            "approval" => return vec!["draft", "approved", "rejected"],
            "approved" => return vec!["draft"],
            "signing" => return vec!["cancelled"],
            "executed" => return vec!["active"],
            "active" => return vec!["expired", "terminated"],
            _ => {}
        }
    }
    TRANSITIONS
        .iter()
        .find(|(current, _)| *current == state)
        .map(|(_, states)| states.to_vec())
        .unwrap_or_default()
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c == '\u{FEFF}' || (c.is_whitespace() && c != '\u{0085}'))
}

pub fn checked_reason(reason: &str) -> Option<String> {
    let reason = js_trim(reason);
    if (3..=4000).contains(&reason.chars().count()) {
        Some(reason.to_owned())
    } else {
        None
    }
}

const KEY_UNAVAILABLE: &str =
    "secure request key is unavailable; reload the page, then try again";

fn nonce_valid(nonce: &str) -> bool {
    nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn transition_key(
    id: &str,
    expected_version: i64,
    state: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let reason = js_trim(reason);
    Some(command_key(
        "legal-transition",
        &[nonce, id, &version, state, reason],
    ))
}

pub fn checked_owner(owner: &str) -> Option<String> {
    let owner = js_trim(owner);
    if !owner.is_empty() && owner.chars().count() <= 200 && !owner.chars().any(char::is_control) {
        Some(owner.to_owned())
    } else {
        None
    }
}

pub fn assignable_state(state: &str) -> bool {
    !matches!(
        state,
        "archived" | "cancelled" | "closed" | "completed" | "terminated" | "expired"
    )
}

pub fn assign_key(
    id: &str,
    expected_version: i64,
    owner: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let owner = js_trim(owner);
    let reason = js_trim(reason);
    Some(command_key(
        "legal-assign",
        &[nonce, id, &version, owner, reason],
    ))
}

pub fn checked_comment(body: &str) -> Option<String> {
    let body = js_trim(body);
    if !body.is_empty()
        && body.chars().count() <= 20_000
        && !body.chars().any(char::is_control)
    {
        Some(body.to_owned())
    } else {
        None
    }
}

pub fn comment_key(
    id: &str,
    expected_version: i64,
    body: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let body = js_trim(body);
    Some(command_key(
        "legal-comment",
        &[nonce, id, &version, "internal", body],
    ))
}

pub const RELATIONS: [&str; 5] = ["related", "evidence", "amends", "obligation", "derived"];

pub fn valid_relation(relation: &str) -> bool {
    RELATIONS.contains(&relation)
}

pub fn checked_target(target: &str) -> Option<String> {
    let target = js_trim(target);
    if !target.is_empty() && target.chars().count() <= 200 && !target.chars().any(char::is_control) {
        Some(target.to_owned())
    } else {
        None
    }
}

pub fn link_key(
    id: &str,
    expected_version: i64,
    target: &str,
    relation: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let target = js_trim(target);
    let relation = js_trim(relation);
    Some(command_key(
        "legal-link",
        &[nonce, id, &version, target, relation],
    ))
}

pub fn checked_name(name: &str) -> Option<String> {
    let name = js_trim(name);
    if !name.is_empty() && name.chars().count() <= 200 && !name.chars().any(char::is_control) {
        Some(name.to_owned())
    } else {
        None
    }
}

pub fn checked_text(body: &str) -> Option<String> {
    let body = js_trim(body);
    if !body.is_empty() && body.chars().count() <= 200_000 {
        Some(body.to_owned())
    } else {
        None
    }
}

pub fn doc_key(
    id: &str,
    expected_version: i64,
    name: &str,
    body: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let name = js_trim(name);
    let body = js_trim(body);
    Some(command_key(
        "legal-document",
        &[nonce, id, &version, name, body],
    ))
}

pub fn hold_key(
    id: &str,
    expected_version: i64,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let reason = js_trim(reason);
    Some(command_key(
        "legal-hold",
        &[nonce, id, &version, reason],
    ))
}

pub trait LegalPort: Send + Sync {
    fn list_kind<'a>(&'a self, kind: &'a str, page: i64) -> Fut<'a, RecordPage>;

    fn list_filtered<'a>(
        &'a self,
        kind: &'a str,
        page: i64,
        state: &'a str,
    ) -> Fut<'a, RecordPage> {
        if state.is_empty() {
            return self.list_kind(kind, page);
        }
        let _ = (kind, page);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "filtered contract lists are unavailable".into(),
            ))
        })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>>;

    fn list_requests<'a>(&'a self, page: i64) -> Fut<'a, RecordPage> {
        self.list_kind("request", page)
    }

    fn get_request<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        self.get_kind("request", id)
    }

    fn list_contracts<'a>(&'a self, page: i64) -> Fut<'a, RecordPage> {
        self.list_kind("contract", page)
    }

    fn get_contract<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        self.get_kind("contract", id)
    }

    fn facts_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<RecordFacts>> {
        let _ = (kind, id);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record state checks are unavailable".into(),
            ))
        })
    }

    fn transition_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        state: &'a str,
        reason: &'a str,
    ) -> Fut<'a, TransitionReceipt> {
        let _ = (kind, id, state, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record state changes are unavailable".into(),
            ))
        })
    }

    fn transition_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        state: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, TransitionReceipt> {
        let _ = (expected_version, expected_state, key);
        self.transition_kind(kind, id, state, reason)
    }

    fn assign_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        owner_id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, AssignReceipt> {
        let _ = (kind, id, owner_id, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record owner changes are unavailable".into(),
            ))
        })
    }

    fn assign_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        owner_id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, AssignReceipt> {
        let _ = (expected_version, expected_state, key);
        self.assign_kind(kind, id, owner_id, reason)
    }

    fn comment_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        body: &'a str,
    ) -> Fut<'a, CommentReceipt> {
        let _ = (kind, id, body);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record comments are unavailable".into(),
            ))
        })
    }

    fn comment_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        body: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, CommentReceipt> {
        let _ = (expected_version, expected_state, key);
        self.comment_kind(kind, id, body)
    }

    fn link_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        target_id: &'a str,
        relation: &'a str,
    ) -> Fut<'a, LinkReceipt> {
        let _ = (kind, id, target_id, relation);
        Box::pin(async move {
            Err(LegalError::Invalid("record links are unavailable".into()))
        })
    }

    fn link_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        target_id: &'a str,
        relation: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LinkReceipt> {
        let _ = (expected_version, expected_state, key);
        self.link_kind(kind, id, target_id, relation)
    }

    fn doc_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        name: &'a str,
        body: &'a str,
    ) -> Fut<'a, DocumentReceipt> {
        let _ = (kind, id, name, body);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record documents are unavailable".into(),
            ))
        })
    }

    fn doc_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        name: &'a str,
        body: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, DocumentReceipt> {
        let _ = (expected_version, expected_state, key);
        self.doc_kind(kind, id, name, body)
    }

    fn hold_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        let _ = (kind, id, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record holds are unavailable".into(),
            ))
        })
    }

    fn hold_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        let _ = (expected_version, expected_state, key);
        self.hold_kind(kind, id, reason)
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

const PAGE_SIZE: i64 = 30;
const MAX_PAGE: i64 = 100_000;

pub struct HttpLegalPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpLegalPort<T> {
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
            out.push((
                CTX_HEADERS[2].to_owned(),
                context.revision().to_string(),
            ));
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
            "{}/api/v1/holdings/{}/legal{}",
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
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, LegalError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, LegalError> {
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

    fn fetch_list(&self, kind: &str, page: i64) -> Result<RecordPage, LegalError> {
        self.fetch_list_state(kind, page, "")
    }

    fn fetch_list_state(
        &self,
        kind: &str,
        page: i64,
        state: &str,
    ) -> Result<RecordPage, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if page < 1 {
            return Err(LegalError::Invalid("page must be at least 1".into()));
        }
        if page > MAX_PAGE {
            return Err(LegalError::Invalid(
                "choose a current Legal page".into(),
            ));
        }
        if state.chars().count() > 40 || state.chars().any(char::is_control) {
            return Err(LegalError::Invalid(
                "choose a current contract filter".into(),
            ));
        }
        let suffix = if state.is_empty() {
            format!("/records?kind={}&page={page}", escape(kind))
        } else {
            format!(
                "/records?kind={}&page={page}&state={}",
                escape(kind),
                escape(state)
            )
        };
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let rows = data
            .get("records")
            .and_then(Value::as_array)
            .ok_or_else(|| LegalError::Unavailable("missing records in Legal response".into()))?;
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let record = record_of(row).ok_or_else(|| {
                LegalError::Unavailable("malformed record row in Legal response".into())
            })?;
            if record.kind != kind || (!state.is_empty() && record.state != state) {
                return Err(LegalError::Unavailable(
                    "malformed record row in Legal response".into(),
                ));
            }
            items.push(record);
        }
        let total = data
            .get("total")
            .and_then(Value::as_i64)
            .ok_or_else(|| LegalError::Unavailable("missing total in Legal response".into()))?;
        let shown = data
            .get("page")
            .and_then(Value::as_i64)
            .ok_or_else(|| LegalError::Unavailable("missing page in Legal response".into()))?;
        if total < 0 || shown < 1 || items.len() as i64 > PAGE_SIZE {
            return Err(LegalError::Unavailable(
                "malformed page in Legal response".into(),
            ));
        }
        Ok(RecordPage {
            has_more: total > shown.saturating_mul(PAGE_SIZE),
            items,
            total,
            page: shown,
        })
    }

    fn fetch_get(&self, kind: &str, id: &str) -> Result<Option<LegalDetail>, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        detail_id(id)?;
        let suffix = format!("/records/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["LEGAL_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let item = data
            .get("item")
            .filter(|value| value.is_object())
            .ok_or_else(|| LegalError::Unavailable("missing item in Legal response".into()))?;
        let record = record_of(item).ok_or_else(|| {
            LegalError::Unavailable("malformed record row in Legal response".into())
        })?;
        if record.kind != kind {
            return Ok(None);
        }
        if record.id != id {
            return Err(LegalError::Unavailable(
                "record id mismatch in Legal response".into(),
            ));
        }
        Ok(Some(LegalDetail {
            doc_count: count_of(&data, "documents")?,
            event_count: count_of(&data, "events")?,
            comment_count: count_of(&data, "comments")?,
            record,
        }))
    }

    fn fetch_facts(&self, kind: &str, id: &str) -> Result<Option<RecordFacts>, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        detail_id(id)?;
        let suffix = format!("/records/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["LEGAL_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let item = data
            .get("item")
            .filter(|value| value.is_object())
            .ok_or_else(|| LegalError::Unavailable("missing item in Legal response".into()))?;
        let record = record_of(item).ok_or_else(|| {
            LegalError::Unavailable("malformed record row in Legal response".into())
        })?;
        if record.kind != kind {
            return Ok(None);
        }
        if record.id != id {
            return Err(LegalError::Unavailable(
                "record id mismatch in Legal response".into(),
            ));
        }
        let version = item
            .get("version")
            .and_then(Value::as_i64)
            .filter(|version| *version > 0)
            .ok_or_else(|| {
                LegalError::Unavailable("missing version in Legal response".into())
            })?;
        let can_edit = data
            .get("can_edit")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                LegalError::Unavailable("missing can_edit in Legal response".into())
            })?;
        let can_hold = data
            .get("can_hold")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                LegalError::Unavailable("missing can_hold in Legal response".into())
            })?;
        Ok(Some(RecordFacts {
            id: record.id,
            version,
            state: record.state,
            can_edit,
            can_hold,
        }))
    }

    fn post_command(&self, body: &str, key: &str) -> Result<TransportResponse, LegalError> {
        if self.slug.is_empty() {
            return Err(LegalError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url("/commands"), &headers, body)
            .map_err(|message| LegalError::Unavailable(message))?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        let (code, message) = error_fields(&reply.body);
        let message = message.unwrap_or_else(|| format!("http {status}"));
        if matches!(
            code.as_deref(),
            Some("PERMISSION_REQUIRED" | "ORIGIN_FORBIDDEN")
        ) {
            return Err(LegalError::Invalid(message));
        }
        Err(FetchError::Http {
            status,
            code,
            message,
        }
        .into_error())
    }

    fn fetch_transition(
        &self,
        kind: &str,
        id: &str,
        state: &str,
        reason: &str,
    ) -> Result<TransitionReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        if state.is_empty() || state.chars().count() > 40 || state.chars().any(char::is_control) {
            return Err(LegalError::Invalid("choose the next state".into()));
        }
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot change this record's state".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| transition_key(id, facts.version, state, &reason, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_transition(
            kind,
            id,
            state,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn post_transition(
        &self,
        kind: &str,
        id: &str,
        state: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<TransitionReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        if !next_states(kind, expected_state).contains(&state) {
            return Err(LegalError::Invalid(format!(
                "this record cannot move to {state} from {expected_state}"
            )));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let body = serde_json::json!({
            "action": "transition",
            "id": id,
            "expectedVersion": expected_version,
            "state": state,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_command(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        if seen_id != Some(id) || seen_version != Some(next_version) || seen_state != Some(state) {
            return Err(LegalError::Unavailable(
                "unexpected Legal transition response".into(),
            ));
        }
        Ok(TransitionReceipt {
            id: id.to_owned(),
            version: next_version,
            state: state.to_owned(),
        })
    }

    fn fetch_transition_exact(
        &self,
        kind: &str,
        id: &str,
        state: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<TransitionReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        if state.is_empty() || state.chars().count() > 40 || state.chars().any(char::is_control) {
            return Err(LegalError::Invalid("choose the next state".into()));
        }
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        self.post_transition(
            kind,
            id,
            state,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn fetch_assign(
        &self,
        kind: &str,
        id: &str,
        owner_id: &str,
        reason: &str,
    ) -> Result<AssignReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let owner = checked_owner(owner_id).ok_or_else(|| {
            LegalError::Invalid("choose an active person to own this record".into())
        })?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot change this record's owner".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| assign_key(id, facts.version, &owner, &reason, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_assign(
            kind,
            id,
            &owner,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn post_assign(
        &self,
        kind: &str,
        id: &str,
        owner: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<AssignReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        if !assignable_state(expected_state) {
            return Err(LegalError::Invalid(
                "reopen this record before changing its owner".into(),
            ));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let body = serde_json::json!({
            "action": "assign",
            "id": id,
            "expectedVersion": expected_version,
            "ownerId": owner,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_command(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal owner change response".into(),
            ));
        }
        Ok(AssignReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
            owner_id: owner.to_owned(),
        })
    }

    fn fetch_assign_exact(
        &self,
        kind: &str,
        id: &str,
        owner_id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<AssignReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let owner = checked_owner(owner_id).ok_or_else(|| {
            LegalError::Invalid("choose an active person to own this record".into())
        })?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        self.post_assign(
            kind,
            id,
            &owner,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn fetch_comment(
        &self,
        kind: &str,
        id: &str,
        body: &str,
    ) -> Result<CommentReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let body = checked_comment(body).ok_or_else(|| {
            LegalError::Invalid(
                "Write a comment of at most 20000 characters".into(),
            )
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot comment on this record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| comment_key(id, facts.version, &body, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_comment(kind, id, &body, facts.version, &facts.state, &key)
    }

    fn post_comment(
        &self,
        kind: &str,
        id: &str,
        body: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<CommentReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let payload = serde_json::json!({
            "action": "comment",
            "id": id,
            "expectedVersion": expected_version,
            "body": body,
            "visibility": "internal",
        })
        .to_string();
        let reply = self.post_command(&payload, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal comment response".into(),
            ));
        }
        Ok(CommentReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
        })
    }

    fn fetch_comment_exact(
        &self,
        kind: &str,
        id: &str,
        body: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<CommentReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let body = checked_comment(body).ok_or_else(|| {
            LegalError::Invalid("Write a comment of at most 20000 characters".into())
        })?;
        self.post_comment(kind, id, &body, expected_version, expected_state, key)
    }

    fn fetch_link(
        &self,
        kind: &str,
        id: &str,
        target_id: &str,
        relation: &str,
    ) -> Result<LinkReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let target = checked_target(target_id).ok_or_else(|| {
            LegalError::Invalid("choose a record to link".into())
        })?;
        if !valid_relation(relation) {
            return Err(LegalError::Invalid(
                "choose how the records relate".into(),
            ));
        }
        if target == id {
            return Err(LegalError::Invalid("choose another record".into()));
        }
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot link this record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| link_key(id, facts.version, &target, relation, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_link(
            kind,
            id,
            &target,
            relation,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn post_link(
        &self,
        kind: &str,
        id: &str,
        target: &str,
        relation: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LinkReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        if target == id {
            return Err(LegalError::Invalid("choose another record".into()));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let body = serde_json::json!({
            "action": "link",
            "id": id,
            "expectedVersion": expected_version,
            "targetId": target,
            "relation": relation,
        })
        .to_string();
        let reply = self.post_command(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal link response".into(),
            ));
        }
        Ok(LinkReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
            target_id: target.to_owned(),
            relation: relation.to_owned(),
        })
    }

    fn fetch_link_exact(
        &self,
        kind: &str,
        id: &str,
        target_id: &str,
        relation: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LinkReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let target = checked_target(target_id).ok_or_else(|| {
            LegalError::Invalid("choose a record to link".into())
        })?;
        if !valid_relation(relation) {
            return Err(LegalError::Invalid(
                "choose how the records relate".into(),
            ));
        }
        self.post_link(
            kind,
            id,
            &target,
            relation,
            expected_version,
            expected_state,
            key,
        )
    }

    fn fetch_doc(
        &self,
        kind: &str,
        id: &str,
        name: &str,
        body: &str,
    ) -> Result<DocumentReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let name = checked_name(name).ok_or_else(|| {
            LegalError::Invalid(
                "Name the document version, at most 200 characters".into(),
            )
        })?;
        let body = checked_text(body).ok_or_else(|| {
            LegalError::Invalid(
                "Write document text of at most 200000 characters".into(),
            )
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot add a document to this record".into(),
            ));
        }
        if facts.state != "draft" {
            return Err(LegalError::Invalid(
                "new content requires a draft record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| doc_key(id, facts.version, &name, &body, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_doc(kind, id, &name, &body, facts.version, &facts.state, &key)
    }

    fn post_doc(
        &self,
        kind: &str,
        id: &str,
        name: &str,
        body: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<DocumentReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        if expected_state != "draft" {
            return Err(LegalError::Invalid(
                "new content requires a draft record".into(),
            ));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let payload = serde_json::json!({
            "action": "document",
            "id": id,
            "expectedVersion": expected_version,
            "name": name,
            "body": body,
        })
        .to_string();
        let reply = self.post_command(&payload, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        let seen_doc = data.get("documentId").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
            || seen_doc.is_none_or(|doc| doc.is_empty())
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal document response".into(),
            ));
        }
        Ok(DocumentReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
            document_id: seen_doc.expect("checked document id").to_owned(),
        })
    }

    fn fetch_doc_exact(
        &self,
        kind: &str,
        id: &str,
        name: &str,
        body: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<DocumentReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let name = checked_name(name).ok_or_else(|| {
            LegalError::Invalid(
                "Name the document version, at most 200 characters".into(),
            )
        })?;
        let body = checked_text(body).ok_or_else(|| {
            LegalError::Invalid(
                "Write document text of at most 200000 characters".into(),
            )
        })?;
        self.post_doc(kind, id, &name, &body, expected_version, expected_state, key)
    }

    fn fetch_hold(
        &self,
        kind: &str,
        id: &str,
        reason: &str,
    ) -> Result<HoldReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_hold {
            return Err(LegalError::Invalid(
                "your role cannot place this record on hold".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| hold_key(id, facts.version, &reason, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_hold(kind, id, &reason, facts.version, &facts.state, &key)
    }

    fn post_hold(
        &self,
        kind: &str,
        id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<HoldReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let payload = serde_json::json!({
            "action": "hold.create",
            "id": id,
            "expectedVersion": expected_version,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_command(&payload, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        let seen_hold = data.get("holdId").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
            || seen_hold.is_none_or(|hold| hold.is_empty())
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal hold response".into(),
            ));
        }
        Ok(HoldReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
            hold_id: seen_hold.expect("checked hold id").to_owned(),
        })
    }

    fn fetch_hold_exact(
        &self,
        kind: &str,
        id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<HoldReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        self.post_hold(kind, id, &reason, expected_version, expected_state, key)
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
    fn into_error(self) -> LegalError {
        match self {
            FetchError::Transport(message) => LegalError::Unavailable(message),
            FetchError::Invalid(message) => LegalError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 => LegalError::Unauthorized,
                403 => LegalError::Forbidden,
                404 => LegalError::NotFound,
                400 | 422 => LegalError::Invalid(message),
                _ => LegalError::Unavailable(message),
            },
        }
    }
}

fn text_of(row: &Value, key: &str) -> Option<String> {
    row.get(key)?.as_str().map(str::to_owned)
}

fn due_of(row: &Value) -> Option<String> {
    match row.get("due_date")? {
        Value::Null => Some(String::new()),
        value => value.as_str().map(str::to_owned),
    }
}

fn record_of(row: &Value) -> Option<LegalRecord> {
    let id = row.get("id")?.as_str()?;
    if id.is_empty() {
        return None;
    }
    Some(LegalRecord {
        id: id.to_owned(),
        kind: text_of(row, "kind")?,
        title: text_of(row, "title")?,
        description: text_of(row, "description")?,
        classification: text_of(row, "classification")?,
        jurisdiction: text_of(row, "jurisdiction")?,
        priority: text_of(row, "priority")?,
        due_date: due_of(row)?,
        owner_id: text_of(row, "owner_id")?,
        state: text_of(row, "state")?,
    })
}

fn detail_id(id: &str) -> Result<(), LegalError> {
    if id.is_empty() {
        return Err(LegalError::Invalid("record id is required".into()));
    }
    if id.chars().count() > 200 || id.chars().any(char::is_control) {
        return Err(LegalError::Invalid(
            "choose a current Legal record".into(),
        ));
    }
    Ok(())
}

fn count_of(data: &Value, key: &str) -> Result<usize, LegalError> {
    data.get(key)
        .and_then(Value::as_array)
        .map(Vec::len)
        .ok_or_else(|| LegalError::Unavailable(format!("missing {key} in Legal response")))
}

fn data_of(body: &str) -> Result<Value, LegalError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| LegalError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| LegalError::Unavailable("missing data envelope".into()))
}

impl<T: Transport + Send + Sync> LegalPort for HttpLegalPort<T> {
    fn list_kind<'a>(&'a self, kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move { self.fetch_list(kind, page) })
    }

    fn list_filtered<'a>(
        &'a self,
        kind: &'a str,
        page: i64,
        state: &'a str,
    ) -> Fut<'a, RecordPage> {
        Box::pin(async move { self.fetch_list_state(kind, page, state) })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        Box::pin(async move { self.fetch_get(kind, id) })
    }

    fn facts_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<RecordFacts>> {
        Box::pin(async move { self.fetch_facts(kind, id) })
    }

    fn transition_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        state: &'a str,
        reason: &'a str,
    ) -> Fut<'a, TransitionReceipt> {
        Box::pin(async move { self.fetch_transition(kind, id, state, reason) })
    }

    fn assign_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        owner_id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, AssignReceipt> {
        Box::pin(async move { self.fetch_assign(kind, id, owner_id, reason) })
    }

    fn comment_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        body: &'a str,
    ) -> Fut<'a, CommentReceipt> {
        Box::pin(async move { self.fetch_comment(kind, id, body) })
    }

    fn transition_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        state: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, TransitionReceipt> {
        Box::pin(async move {
            self.fetch_transition_exact(
                kind,
                id,
                state,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn assign_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        owner_id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, AssignReceipt> {
        Box::pin(async move {
            self.fetch_assign_exact(
                kind,
                id,
                owner_id,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn comment_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        body: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, CommentReceipt> {
        Box::pin(async move {
            self.fetch_comment_exact(kind, id, body, expected_version, expected_state, key)
        })
    }

    fn link_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        target_id: &'a str,
        relation: &'a str,
    ) -> Fut<'a, LinkReceipt> {
        Box::pin(async move { self.fetch_link(kind, id, target_id, relation) })
    }

    fn link_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        target_id: &'a str,
        relation: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LinkReceipt> {
        Box::pin(async move {
            self.fetch_link_exact(
                kind,
                id,
                target_id,
                relation,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn doc_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        name: &'a str,
        body: &'a str,
    ) -> Fut<'a, DocumentReceipt> {
        Box::pin(async move { self.fetch_doc(kind, id, name, body) })
    }

    fn doc_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        name: &'a str,
        body: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, DocumentReceipt> {
        Box::pin(async move {
            self.fetch_doc_exact(kind, id, name, body, expected_version, expected_state, key)
        })
    }

    fn hold_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        Box::pin(async move { self.fetch_hold(kind, id, reason) })
    }

    fn hold_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        Box::pin(async move {
            self.fetch_hold_exact(kind, id, reason, expected_version, expected_state, key)
        })
    }
}

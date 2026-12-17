use std::collections::BTreeSet;
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{error_code, error_message, escape};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    pub id: String,
    pub document_id: String,
    pub expires_at: i64,
    pub user_id: Option<String>,
    pub name: String,
    pub version: i64,
    pub checksum: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalPreference {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocSummary {
    pub name: String,
    pub body: String,
    pub version: i64,
    pub checksum: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentRow {
    pub body: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvelopeRow {
    pub id: String,
    pub state: String,
    pub consent: String,
    pub signer_state: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingRow {
    pub id: String,
    pub title: String,
    pub state: String,
    pub minutes: String,
    pub amount: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalPurchase {
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareDetail {
    pub share_id: String,
    pub kind: String,
    pub doc: DocSummary,
    pub comments: Vec<CommentRow>,
    pub envelopes: Vec<EnvelopeRow>,
    pub billing: Vec<BillingRow>,
    pub signing_enabled: bool,
    pub purchase: Option<PortalPurchase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub shares: Vec<Share>,
    pub detail: Option<ShareDetail>,
    pub preferences: PortalPreference,
    pub command_scope: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegalPortalError {
    Unauthorized,
    Forbidden(String),
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for LegalPortalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LegalPortalError::Unauthorized => write!(f, "unauthorized"),
            LegalPortalError::Forbidden(message) => write!(f, "forbidden: {message}"),
            LegalPortalError::NotFound => write!(f, "not found"),
            LegalPortalError::Conflict(message) => write!(f, "conflict: {message}"),
            LegalPortalError::Unavailable(message) => write!(f, "unavailable: {message}"),
            LegalPortalError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for LegalPortalError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, LegalPortalError>> + Send + 'a>>;

pub trait LegalPortalPort: Send + Sync {
    fn list_shares<'a>(&'a self) -> Fut<'a, Vec<Share>>;

    fn get_share<'a>(&'a self, share_id: &'a str) -> Fut<'a, Option<ShareDetail>>;

    fn snapshot<'a>(&'a self, share_id: Option<&'a str>) -> Fut<'a, Snapshot>;

    fn preferences<'a>(&'a self) -> Fut<'a, PortalPreference>;

    fn continue_target<'a>(&'a self, share_id: &'a str) -> Fut<'a, String>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

const MAX_SHARES: usize = 100;
const MAX_COMMENTS: usize = 100;
const MAX_BILLING: usize = 100;
const MAX_ENVELOPES: usize = 10;
const MAX_TEXT_BYTES: usize = 1024;
const SAFE_INT: i64 = 9_007_199_254_740_991;
const RESERVED: [&str; 3] = ["quick-access", "presentation-snapshot", "continue"];

pub struct HttpLegalPortalPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpLegalPortalPort<T> {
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
            "{}/api/legal-portal/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        valid_slug(&self.slug)?;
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, LegalPortalError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, LegalPortalError> {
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

    fn fetch_list(&self) -> Result<Vec<Share>, LegalPortalError> {
        let reply = self.get("")?;
        let data = data_of(&reply.body)?;
        shares_of(&data)
    }

    fn fetch_get(&self, share_id: &str) -> Result<Option<ShareDetail>, LegalPortalError> {
        detail_id(share_id)?;
        if RESERVED.contains(&share_id) {
            return Err(LegalPortalError::Invalid(
                "choose a current Legal portal share".into(),
            ));
        }
        let suffix = format!("/{}", escape(share_id));
        let Some(reply) = self.get_opt(&suffix, &["LEGAL_SHARE_UNAVAILABLE", "NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        Ok(Some(detail_of(&data, share_id, false)?))
    }

    fn fetch_snapshot(&self, share_id: Option<&str>) -> Result<Snapshot, LegalPortalError> {
        let suffix = match share_id {
            Some(id) => {
                detail_id(id)?;
                format!("/presentation-snapshot?share={}", escape(id))
            }
            None => "/presentation-snapshot".to_owned(),
        };
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        snapshot_of(&data, share_id)
    }

    fn fetch_preferences(&self) -> Result<PortalPreference, LegalPortalError> {
        let reply = self.get("/quick-access")?;
        let data = data_of(&reply.body)?;
        preference_of(&data)
    }

    fn fetch_continue(&self, share_id: &str) -> Result<String, LegalPortalError> {
        detail_id(share_id)?;
        let suffix = format!("/continue?share={}", escape(share_id));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let target = data
            .get("target")
            .and_then(Value::as_str)
            .filter(|value| valid_target(value))
            .ok_or_else(|| {
                LegalPortalError::Unavailable("malformed target in Legal portal response".into())
            })?;
        Ok(target.to_owned())
    }
}

impl<T: Transport + Send + Sync> LegalPortalPort for HttpLegalPortalPort<T> {
    fn list_shares<'a>(&'a self) -> Fut<'a, Vec<Share>> {
        Box::pin(async move { self.fetch_list() })
    }

    fn get_share<'a>(&'a self, share_id: &'a str) -> Fut<'a, Option<ShareDetail>> {
        Box::pin(async move { self.fetch_get(share_id) })
    }

    fn snapshot<'a>(&'a self, share_id: Option<&'a str>) -> Fut<'a, Snapshot> {
        Box::pin(async move { self.fetch_snapshot(share_id) })
    }

    fn preferences<'a>(&'a self) -> Fut<'a, PortalPreference> {
        Box::pin(async move { self.fetch_preferences() })
    }

    fn continue_target<'a>(&'a self, share_id: &'a str) -> Fut<'a, String> {
        Box::pin(async move { self.fetch_continue(share_id) })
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
    fn into_error(self) -> LegalPortalError {
        match self {
            FetchError::Transport(message) => LegalPortalError::Unavailable(message),
            FetchError::Invalid(message) => LegalPortalError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 => LegalPortalError::Unauthorized,
                403 => LegalPortalError::Forbidden(message),
                404 => LegalPortalError::NotFound,
                409 => LegalPortalError::Conflict(message),
                400 | 422 => LegalPortalError::Invalid(message),
                _ => LegalPortalError::Unavailable(message),
            },
        }
    }
}

fn malformed() -> LegalPortalError {
    LegalPortalError::Unavailable("malformed row in Legal portal response".into())
}

fn valid_slug(slug: &str) -> Result<(), FetchError> {
    if slug.is_empty() {
        return Err(FetchError::Invalid("holding slug is required".into()));
    }
    if slug.len() > 128
        || !slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
    {
        return Err(FetchError::Invalid("choose a current Legal portal".into()));
    }
    Ok(())
}

fn detail_id(id: &str) -> Result<(), LegalPortalError> {
    if id.is_empty() {
        return Err(LegalPortalError::Invalid("record id is required".into()));
    }
    if id.encode_utf16().count() > 200 || id.contains('/') || id.chars().any(char::is_control) {
        return Err(LegalPortalError::Invalid(
            "choose a current Legal portal share".into(),
        ));
    }
    Ok(())
}

fn valid_target(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 2048
        && value.starts_with("/legal-portal/")
        && value.contains("?share=")
        && !value.contains('\\')
        && !value.chars().any(char::is_control)
}

fn data_of(body: &str) -> Result<Value, LegalPortalError> {
    let root: Value = serde_json::from_str(body)
        .map_err(|error| LegalPortalError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| LegalPortalError::Unavailable("missing data envelope".into()))
}

fn text_of(row: &Value, key: &str) -> Option<String> {
    row.get(key)?.as_str().map(str::to_owned)
}

fn bounded_text(row: &Value, key: &str) -> Option<String> {
    let value = text_of(row, key)?;
    if value.is_empty() || value.len() > MAX_TEXT_BYTES {
        return None;
    }
    Some(value)
}

fn safe_int(row: &Value, key: &str) -> Option<i64> {
    row.get(key)?
        .as_i64()
        .filter(|value| value.abs() <= SAFE_INT)
}

fn exact_keys(row: &Value, want: &[&str]) -> bool {
    let Some(object) = row.as_object() else {
        return false;
    };
    let mut got: Vec<&str> = object.keys().map(String::as_str).collect();
    got.sort_unstable();
    let mut want = want.to_vec();
    want.sort_unstable();
    got == want
}

fn share_of(row: &Value) -> Option<Share> {
    if !exact_keys(
        row,
        &[
            "checksum",
            "document_id",
            "expires_at",
            "id",
            "name",
            "user_id",
            "version",
        ],
    ) {
        return None;
    }
    let expires_at = safe_int(row, "expires_at").filter(|value| *value >= 1)?;
    let version = safe_int(row, "version").filter(|value| *value >= 0)?;
    let user_id = match row.get("user_id") {
        Some(Value::Null) => None,
        Some(_) => Some(bounded_text(row, "user_id")?),
        None => return None,
    };
    Some(Share {
        id: bounded_text(row, "id")?,
        document_id: bounded_text(row, "document_id")?,
        expires_at,
        user_id,
        name: bounded_text(row, "name")?,
        version,
        checksum: bounded_text(row, "checksum")?,
    })
}

fn shares_of(data: &Value) -> Result<Vec<Share>, LegalPortalError> {
    let rows = data.as_array().ok_or_else(|| {
        LegalPortalError::Unavailable("missing shares in Legal portal response".into())
    })?;
    if rows.len() > MAX_SHARES {
        return Err(malformed());
    }
    rows.iter()
        .map(share_of)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(malformed)
}

fn preference_of(data: &Value) -> Result<PortalPreference, LegalPortalError> {
    if !exact_keys(data, &["pinnedIds", "version"]) {
        return Err(malformed());
    }
    let version = safe_int(data, "version")
        .filter(|value| *value >= 0)
        .ok_or_else(malformed)?;
    let pinned_ids = match data.get("pinnedIds") {
        Some(Value::Null) => None,
        Some(Value::Array(rows)) => {
            if rows.len() > 6 {
                return Err(malformed());
            }
            let mut seen = BTreeSet::new();
            let mut ids = Vec::with_capacity(rows.len());
            for row in rows {
                let Some(id) = row.as_str() else {
                    return Err(malformed());
                };
                let units = id.encode_utf16().count();
                if units == 0 || units > 240 || !seen.insert(id.to_owned()) {
                    return Err(malformed());
                }
                ids.push(id.to_owned());
            }
            Some(ids)
        }
        _ => return Err(malformed()),
    };
    Ok(PortalPreference {
        pinned_ids,
        version,
    })
}

fn row_text(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) | None => Some(String::new()),
        _ => None,
    }
}

fn doc_of(row: &Value) -> Option<DocSummary> {
    if !row.is_object() {
        return None;
    }
    let body = match row.get("body") {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Null) | None => String::new(),
        _ => return None,
    };
    Some(DocSummary {
        name: bounded_text(row, "name")?,
        body,
        version: safe_int(row, "version").filter(|value| *value >= 0)?,
        checksum: bounded_text(row, "checksum")?,
    })
}

fn comment_of(row: &Value) -> Option<CommentRow> {
    if !row.is_object() {
        return None;
    }
    Some(CommentRow {
        body: row_text(row, "body")?,
        created_at: safe_int(row, "created_at").filter(|value| *value >= 0)?,
    })
}

fn envelope_of(row: &Value) -> Option<EnvelopeRow> {
    if !row.is_object() {
        return None;
    }
    let id = row_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(EnvelopeRow {
        id,
        state: row_text(row, "state")?,
        consent: row_text(row, "consent")?,
        signer_state: row_text(row, "signer_state")?,
        expires_at: safe_int(row, "expires_at").filter(|value| *value >= 0)?,
    })
}

fn billing_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

fn billing_of(row: &Value) -> Option<BillingRow> {
    if !row.is_object() {
        return None;
    }
    let id = row_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    let data = row.get("data");
    if data.is_some_and(|value| !value.is_null() && !value.is_object()) {
        return None;
    }
    let cell = data.and_then(Value::as_object);
    Some(BillingRow {
        id,
        title: row_text(row, "title")?,
        state: row_text(row, "state")?,
        minutes: billing_text(cell.and_then(|object| object.get("minutes"))),
        amount: billing_text(cell.and_then(|object| object.get("amount"))),
    })
}

fn purchase_of(row: &Value) -> Option<Option<PortalPurchase>> {
    match row.get("purchase") {
        None => Some(None),
        Some(value) => {
            if !exact_keys(value, &["history", "revision", "settleExisting"]) {
                return None;
            }
            Some(Some(PortalPurchase {
                settle_existing: value.get("settleExisting")?.as_bool()?,
                history: value.get("history")?.as_bool()?,
                revision: bounded_text(value, "revision")?,
            }))
        }
    }
}

fn rows_of<T>(
    data: &Value,
    key: &str,
    cap: usize,
    of: fn(&Value) -> Option<T>,
) -> Result<Vec<T>, LegalPortalError> {
    let rows = data.get(key).and_then(Value::as_array).ok_or_else(|| {
        LegalPortalError::Unavailable(format!("missing {key} in Legal portal response"))
    })?;
    if rows.len() > cap {
        return Err(malformed());
    }
    rows.iter()
        .map(of)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(malformed)
}

fn detail_of(
    data: &Value,
    want: &str,
    from_snapshot: bool,
) -> Result<ShareDetail, LegalPortalError> {
    if !data.is_object() {
        return Err(malformed());
    }
    let allowed: &[&str] = &[
        "billing",
        "comments",
        "doc",
        "envelopes",
        "kind",
        "purchase",
        "shareId",
        "signingEnabled",
    ];
    let keys: Vec<&str> = data
        .as_object()
        .map(|object| object.keys().map(String::as_str).collect())
        .unwrap_or_default();
    if from_snapshot && !keys.contains(&"signingEnabled") {
        return Err(malformed());
    }
    if !keys.iter().all(|key| allowed.contains(key)) {
        return Err(malformed());
    }
    for key in ["shareId", "kind", "doc", "comments", "envelopes", "billing"] {
        if !keys.contains(&key) {
            return Err(malformed());
        }
    }
    let share_id = bounded_text(data, "shareId").ok_or_else(malformed)?;
    if share_id != want {
        return Err(LegalPortalError::Unavailable(
            "share id mismatch in Legal portal response".into(),
        ));
    }
    let signing_enabled = match data.get("signingEnabled") {
        Some(Value::Bool(false)) => false,
        Some(_) => return Err(malformed()),
        None => false,
    };
    let doc = data.get("doc").and_then(doc_of).ok_or_else(|| {
        LegalPortalError::Unavailable("shared document unavailable in Legal portal response".into())
    })?;
    Ok(ShareDetail {
        share_id,
        kind: bounded_text(data, "kind").ok_or_else(malformed)?,
        doc,
        comments: rows_of(data, "comments", MAX_COMMENTS, comment_of)?,
        envelopes: rows_of(data, "envelopes", MAX_ENVELOPES, envelope_of)?,
        billing: rows_of(data, "billing", MAX_BILLING, billing_of)?,
        signing_enabled,
        purchase: purchase_of(data).ok_or_else(malformed)?,
    })
}

fn snapshot_of(data: &Value, selected: Option<&str>) -> Result<Snapshot, LegalPortalError> {
    let Some(object) = data.as_object() else {
        return Err(malformed());
    };
    let keys: Vec<&str> = object.keys().map(String::as_str).collect();
    if !keys
        .iter()
        .all(|key| ["commandScope", "initial", "initialDetail", "preferences"].contains(key))
    {
        return Err(malformed());
    }
    for key in ["initial", "preferences", "commandScope"] {
        if !keys.contains(&key) {
            return Err(malformed());
        }
    }
    let has_detail = keys.contains(&"initialDetail");
    if selected.is_some() != has_detail {
        return Err(malformed());
    }
    let scope = text_of(data, "commandScope").ok_or_else(malformed)?;
    if scope.len() != 64
        || !scope
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(malformed());
    }
    let shares = shares_of(data.get("initial").ok_or_else(|| {
        LegalPortalError::Unavailable("missing shares in Legal portal response".into())
    })?)?;
    let preferences = match data.get("preferences") {
        Some(value) => preference_of(value)?,
        None => return Err(malformed()),
    };
    let detail = match (selected, has_detail) {
        (Some(want), true) => Some(detail_of(
            data.get("initialDetail").ok_or_else(malformed)?,
            want,
            true,
        )?),
        (None, false) => None,
        _ => return Err(malformed()),
    };
    Ok(Snapshot {
        shares,
        detail,
        preferences,
        command_scope: scope,
    })
}

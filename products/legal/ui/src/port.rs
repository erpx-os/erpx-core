use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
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
pub enum LegalError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for LegalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LegalError::Unauthorized => write!(f, "unauthorized"),
            LegalError::NotFound => write!(f, "not found"),
            LegalError::Unavailable(message) => write!(f, "unavailable: {message}"),
            LegalError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for LegalError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, LegalError>> + Send + 'a>>;

pub trait LegalPort: Send + Sync {
    fn list_requests<'a>(&'a self, page: i64) -> Fut<'a, RecordPage>;
    fn get_request<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LegalDetail>>;
    fn list_contracts<'a>(&'a self, page: i64) -> Fut<'a, RecordPage>;
    fn get_contract<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LegalDetail>>;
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

    fn list_kind(&self, kind: &str, page: i64) -> Result<RecordPage, LegalError> {
        if page < 1 {
            return Err(LegalError::Invalid("page must be at least 1".into()));
        }
        let suffix = format!("/records?kind={}&page={page}", escape(kind));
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
            if record.kind != kind {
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
        Ok(RecordPage {
            has_more: total > shown.saturating_mul(PAGE_SIZE),
            items,
            total,
            page: shown,
        })
    }

    fn get_kind(&self, kind: &str, id: &str) -> Result<Option<LegalDetail>, LegalError> {
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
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
                401 | 403 => LegalError::Unauthorized,
                404 => LegalError::NotFound,
                400 | 422 => LegalError::Invalid(message),
                _ => LegalError::Unavailable(message),
            },
        }
    }
}

fn error_message(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("message")?
        .as_str()
        .map(str::to_owned)
}

fn error_code(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?.get("code")?.as_str().map(str::to_owned)
}

fn escape(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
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
    fn list_requests<'a>(&'a self, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move { self.list_kind("request", page) })
    }

    fn get_request<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        Box::pin(async move { self.get_kind("request", id) })
    }

    fn list_contracts<'a>(&'a self, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move { self.list_kind("contract", page) })
    }

    fn get_contract<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        Box::pin(async move { self.get_kind("contract", id) })
    }
}

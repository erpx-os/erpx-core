use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub id: String,
    pub number: String,
    pub counterparty: String,
    pub total_minor: i64,
    pub currency: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocPage {
    pub items: Vec<Doc>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SalesError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for SalesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SalesError::Unauthorized => write!(f, "unauthorized"),
            SalesError::NotFound => write!(f, "not found"),
            SalesError::Unavailable(message) => write!(f, "unavailable: {message}"),
            SalesError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for SalesError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, SalesError>> + Send + 'a>>;

pub trait SalesPort: Send + Sync {
    fn list_quotes<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage>;
    fn get_quote<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>>;
    fn list_orders<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage>;
    fn get_order<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpSalesPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpSalesPort<T> {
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
            "{}/api/v1/holdings/{}{}",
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, SalesError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, SalesError> {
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
    fn into_error(self) -> SalesError {
        match self {
            FetchError::Transport(message) => SalesError::Unavailable(message),
            FetchError::Invalid(message) => SalesError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => SalesError::Unauthorized,
                404 => SalesError::NotFound,
                400 | 422 => SalesError::Invalid(message),
                _ => SalesError::Unavailable(message),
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

fn text_req(row: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn num_req(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn doc_of(row: &Value, kind: &str) -> Option<Doc> {
    if row.get("kind").and_then(Value::as_str) != Some(kind) {
        return None;
    }
    let subtotal = num_req(row, "subtotal_minor")?;
    let tax = num_req(row, "tax_minor")?;
    let total = subtotal.checked_add(tax)?;
    if let Some(declared) = row.get("total_minor") {
        if declared.as_i64() != Some(total) {
            return None;
        }
    }
    text_req(row, &["party_id"])?;
    Some(Doc {
        id: text_req(row, &["id"])?,
        number: text_req(row, &["number"])?,
        counterparty: text_req(row, &["party_name"]).unwrap_or_default(),
        total_minor: total,
        currency: text_req(row, &["currency"])?,
        state: text_req(row, &["state", "status"])?,
    })
}

fn data_of(body: &str) -> Result<Value, SalesError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| SalesError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| SalesError::Unavailable("missing data envelope".into()))
}

fn kind_suffix(kind: &str, cursor: Option<&str>) -> String {
    let mut suffix = format!("/sales/documents?kind={kind}");
    if let Some(cursor) = cursor.filter(|value| !value.is_empty()) {
        suffix.push_str(&format!("&cursor={}", escape(cursor)));
    }
    suffix
}

fn page_of(data: &Value, kind: &str) -> Result<DocPage, SalesError> {
    let rows = data.get("items").and_then(Value::as_array).ok_or_else(|| {
        SalesError::Unavailable("missing items in sales documents response".into())
    })?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(
            doc_of(row, kind)
                .ok_or_else(|| SalesError::Unavailable("malformed sales document row".into()))?,
        );
    }
    Ok(DocPage {
        items,
        next_cursor: cursor_of(data)?,
    })
}

fn cursor_of(data: &Value) -> Result<Option<String>, SalesError> {
    for key in ["nextCursor", "next_cursor"] {
        if let Some(value) = data.get(key) {
            return match value {
                Value::Null => Ok(None),
                Value::String(text) => Ok(Some(text.clone())),
                _ => Err(SalesError::Unavailable(
                    "malformed nextCursor in sales documents response".into(),
                )),
            };
        }
    }
    Err(SalesError::Unavailable(
        "missing nextCursor in sales documents response".into(),
    ))
}

impl<T: Transport + Send + Sync> SalesPort for HttpSalesPort<T> {
    fn list_quotes<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get(&kind_suffix("quote", cursor))?;
            page_of(&data_of(&reply.body)?, "quote")
        })
    }

    fn get_quote<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move { self.get_doc(id, "quote", "quote id is required").await })
    }

    fn list_orders<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get(&kind_suffix("sales", cursor))?;
            page_of(&data_of(&reply.body)?, "sales")
        })
    }

    fn get_order<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move {
            self.get_doc(id, "sales", "sales order id is required")
                .await
        })
    }
}

impl<T: Transport> HttpSalesPort<T> {
    async fn get_doc(
        &self,
        id: &str,
        kind: &str,
        missing: &str,
    ) -> Result<Option<Doc>, SalesError> {
        if id.is_empty() {
            return Err(SalesError::Invalid(missing.into()));
        }
        let suffix = format!("/commerce/orders/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["ORDER_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let bad = || SalesError::Unavailable("malformed sales document detail".into());
        let row = data
            .get("order")
            .filter(|value| value.is_object())
            .ok_or_else(bad)?;
        data.get("lines")
            .and_then(Value::as_array)
            .filter(|rows| !rows.is_empty() && rows.iter().all(Value::is_object))
            .ok_or_else(bad)?;
        let found = text_req(row, &["kind"]).ok_or_else(bad)?;
        if found != kind {
            return Ok(None);
        }
        let doc = doc_of(row, kind).ok_or_else(bad)?;
        if doc.id != id {
            return Err(SalesError::Unavailable("sales document id mismatch".into()));
        }
        Ok(Some(doc))
    }
}

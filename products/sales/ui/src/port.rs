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
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, SalesError> {
        if self.slug.is_empty() {
            return Err(SalesError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(SalesError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, SalesError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(SalesError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn map_status(status: u16, body: &str) -> SalesError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => SalesError::Unauthorized,
        404 => SalesError::NotFound,
        400 | 422 => SalesError::Invalid(message),
        _ => SalesError::Unavailable(message),
    }
}

fn error_message(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("message")?
        .as_str()
        .map(str::to_owned)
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

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn minor_of(row: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
        .unwrap_or(0)
}

fn total_of(row: &Value) -> i64 {
    if let Some(total) = row.get("total_minor").and_then(Value::as_i64) {
        return total;
    }
    minor_of(row, &["subtotal_minor"]) + minor_of(row, &["tax_minor"])
}

fn doc_of(row: &Value) -> Option<Doc> {
    let id = row.get("id")?.as_str()?.to_owned();
    let number = {
        let found = text_of(row, &["number"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Doc {
        id,
        number,
        counterparty: text_of(row, &["party_name", "party_id", "counterparty"]),
        total_minor: total_of(row),
        currency: text_of(row, &["currency"]),
        state: text_of(row, &["status", "state"]),
    })
}

fn data_of(body: &str) -> Result<Value, SalesError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| SalesError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| SalesError::Unavailable("missing data envelope".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

fn kind_suffix(kind: &str, cursor: Option<&str>) -> String {
    let mut suffix = format!("/sales/documents?kind={kind}");
    if let Some(cursor) = cursor.filter(|value| !value.is_empty()) {
        suffix.push_str(&format!("&cursor={}", escape(cursor)));
    }
    suffix
}

fn page_of(data: &Value) -> DocPage {
    DocPage {
        items: data
            .get("items")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(doc_of).collect())
            .unwrap_or_default(),
        next_cursor: data
            .get("nextCursor")
            .and_then(Value::as_str)
            .or_else(|| data.get("next_cursor").and_then(Value::as_str))
            .map(str::to_owned),
    }
}

impl<T: Transport + Send + Sync> SalesPort for HttpSalesPort<T> {
    fn list_quotes<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get(&kind_suffix("quote", cursor))?;
            Ok(page_of(&data_of(&reply.body)?))
        })
    }

    fn get_quote<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move { self.get_doc(id, "quote", "quote id is required").await })
    }

    fn list_orders<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get(&kind_suffix("sales", cursor))?;
            Ok(page_of(&data_of(&reply.body)?))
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
        let Some(reply) = self.get_opt(&suffix)? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let row = nested(&data, "order");
        let found = text_of(row, &["kind"]);
        if !found.is_empty() && found != kind {
            return Ok(None);
        }
        Ok(doc_of(row))
    }
}

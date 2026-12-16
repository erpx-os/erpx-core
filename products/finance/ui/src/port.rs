use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invoice {
    pub id: String,
    pub number: String,
    pub counterparty: String,
    pub total_minor: i64,
    pub currency: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Journal {
    pub id: String,
    pub number: String,
    pub memo: String,
    pub total_minor: i64,
    pub currency: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoicePage {
    pub items: Vec<Invoice>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalPage {
    pub items: Vec<Journal>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinanceError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for FinanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FinanceError::Unauthorized => write!(f, "unauthorized"),
            FinanceError::NotFound => write!(f, "not found"),
            FinanceError::Unavailable(message) => write!(f, "unavailable: {message}"),
            FinanceError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for FinanceError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, FinanceError>> + Send + 'a>>;

pub trait FinancePort: Send + Sync {
    fn list_invoices<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, InvoicePage>;
    fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>>;
    fn list_journals<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, JournalPage>;
    fn get_journal<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Journal>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpFinancePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpFinancePort<T> {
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
            "{}/api/v1/holdings/{}/finance{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, FinanceError> {
        if self.slug.is_empty() {
            return Err(FinanceError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(FinanceError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, FinanceError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(FinanceError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn map_status(status: u16, body: &str) -> FinanceError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => FinanceError::Unauthorized,
        404 => FinanceError::NotFound,
        400 | 422 => FinanceError::Invalid(message),
        _ => FinanceError::Unavailable(message),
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

fn invoice_of(row: &Value) -> Option<Invoice> {
    let id = row.get("id")?.as_str()?.to_owned();
    let number = {
        let found = text_of(row, &["number", "invoice_number"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Invoice {
        id,
        number,
        counterparty: text_of(row, &["counterparty", "party_name", "party_id"]),
        total_minor: minor_of(row, &["total_minor", "totalMinor"]),
        currency: text_of(row, &["currency"]),
        state: text_of(row, &["status", "state"]),
    })
}

fn journal_of(row: &Value) -> Option<Journal> {
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| row.get("journal_id").and_then(Value::as_str).map(str::to_owned))?;
    let number = {
        let found = text_of(row, &["number", "journal_number"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Journal {
        id,
        number,
        memo: text_of(row, &["memo", "description"]),
        total_minor: minor_of(row, &["debit", "total_minor", "totalMinor"]),
        currency: text_of(row, &["currency"]),
        state: text_of(row, &["status", "state"]),
    })
}

fn data_of(body: &str) -> Result<Value, FinanceError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| FinanceError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| FinanceError::Unavailable("missing data envelope".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

fn cursor_suffix(cursor: Option<&str>) -> String {
    match cursor {
        Some(cursor) if !cursor.is_empty() => format!("?cursor={}", escape(cursor)),
        _ => String::new(),
    }
}

impl<T: Transport + Send + Sync> FinancePort for HttpFinancePort<T> {
    fn list_invoices<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
        Box::pin(async move {
            let suffix = format!("/invoices{}", cursor_suffix(cursor));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("items")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(invoice_of).collect())
                .unwrap_or_default();
            Ok(InvoicePage {
                items,
                next_cursor: data
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
    }

    fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(FinanceError::Invalid("invoice id is required".into()));
            }
            let suffix = format!("/invoices/{}/workspace", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(invoice_of(nested(&data, "invoice")))
        })
    }

    fn list_journals<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
        Box::pin(async move {
            let suffix = format!("/journals{}", cursor_suffix(cursor));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("journals")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(journal_of).collect())
                .unwrap_or_default();
            Ok(JournalPage {
                items,
                next_cursor: data
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
    }

    fn get_journal<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Journal>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(FinanceError::Invalid("journal id is required".into()));
            }
            let suffix = format!("/journals/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(journal_of(nested(&data, "journal")))
        })
    }
}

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
            message: error_message(&reply.body)
                .unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, FinanceError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, FinanceError> {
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

    fn invoice_page(&self, cursor: Option<&str>) -> Result<InvoicePage, FinanceError> {
        let suffix = format!("/invoices{}", cursor_suffix(cursor));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let items = rows_of(&data, "items", "invoice")?
            .iter()
            .map(|row| {
                invoice_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed invoice row".into()))
            })
            .collect::<Result<Vec<Invoice>, FinanceError>>()?;
        Ok(InvoicePage {
            items,
            next_cursor: cursor_of(&data, "invoice")?,
        })
    }

    fn journal_page(&self, cursor: Option<&str>) -> Result<JournalPage, FinanceError> {
        let suffix = format!("/journals{}", cursor_suffix(cursor));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let items = rows_of(&data, "journals", "journal")?
            .iter()
            .map(|row| {
                let total = req_minor(row, "debit")
                    .ok_or_else(|| FinanceError::Unavailable("malformed journal row".into()))?;
                journal_of(row, total)
                    .ok_or_else(|| FinanceError::Unavailable("malformed journal row".into()))
            })
            .collect::<Result<Vec<Journal>, FinanceError>>()?;
        Ok(JournalPage {
            items,
            next_cursor: cursor_of(&data, "journal")?,
        })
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
    fn into_error(self) -> FinanceError {
        match self {
            FetchError::Transport(message) => FinanceError::Unavailable(message),
            FetchError::Invalid(message) => FinanceError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => FinanceError::Unauthorized,
                404 => FinanceError::NotFound,
                400 | 422 => FinanceError::Invalid(message),
                _ => FinanceError::Unavailable(message),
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
    root.get("error")?
        .get("code")?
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

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn req_minor(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn invoice_of(row: &Value) -> Option<Invoice> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(Invoice {
        id,
        number: req_text(row, "invoice_number")?,
        counterparty: req_text(row, "party_name")?,
        total_minor: req_minor(row, "total_minor")?,
        currency: req_text(row, "currency")?,
        state: req_text(row, "status")?,
    })
}

fn journal_of(row: &Value, total_minor: i64) -> Option<Journal> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(Journal {
        id,
        number: req_text(row, "journal_number")?,
        memo: req_text(row, "memo")?,
        total_minor,
        currency: req_text(row, "currency")?,
        state: req_text(row, "status")?,
    })
}

fn rows_of<'a>(data: &'a Value, key: &str, label: &str) -> Result<&'a Vec<Value>, FinanceError> {
    data.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| FinanceError::Unavailable(format!("missing {label} list")))
}

fn cursor_of(data: &Value, label: &str) -> Result<Option<String>, FinanceError> {
    match data.get("nextCursor") {
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() => Ok(Some(value.clone())),
        _ => Err(FinanceError::Unavailable(format!("malformed {label} cursor"))),
    }
}

fn journal_total(lines: &[Value]) -> Result<i64, FinanceError> {
    let mut total = 0i64;
    for line in lines {
        let debit = req_minor(line, "debit_minor")
            .ok_or_else(|| FinanceError::Unavailable("malformed journal line".into()))?;
        total = total
            .checked_add(debit)
            .ok_or_else(|| FinanceError::Unavailable("malformed journal line".into()))?;
    }
    Ok(total)
}

fn data_of(body: &str) -> Result<Value, FinanceError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| FinanceError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| FinanceError::Unavailable("missing data envelope".into()))
}

fn cursor_suffix(cursor: Option<&str>) -> String {
    match cursor {
        Some(cursor) if !cursor.is_empty() => format!("?cursor={}", escape(cursor)),
        _ => String::new(),
    }
}

impl<T: Transport + Send + Sync> FinancePort for HttpFinancePort<T> {
    fn list_invoices<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
        Box::pin(async move { self.invoice_page(cursor) })
    }

    fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(FinanceError::Invalid("invoice id is required".into()));
            }
            let mut seen: Vec<String> = Vec::new();
            let mut cursor: Option<String> = None;
            loop {
                let page = self.invoice_page(cursor.as_deref())?;
                if let Some(found) = page.items.iter().find(|inv| inv.id == id).cloned() {
                    return Ok(Some(found));
                }
                let Some(next) = page.next_cursor else {
                    return Ok(None);
                };
                if seen.contains(&next) {
                    return Err(FinanceError::Unavailable(
                        "invoice list pagination loop".into(),
                    ));
                }
                seen.push(next.clone());
                cursor = Some(next);
            }
        })
    }

    fn list_journals<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
        Box::pin(async move { self.journal_page(cursor) })
    }

    fn get_journal<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Journal>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(FinanceError::Invalid("journal id is required".into()));
            }
            let suffix = format!("/journals/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["JOURNAL_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("journal")
                .ok_or_else(|| FinanceError::Unavailable("missing journal".into()))?;
            let lines = data
                .get("lines")
                .and_then(Value::as_array)
                .ok_or_else(|| FinanceError::Unavailable("missing journal lines".into()))?;
            let total = journal_total(lines)?;
            let journal = journal_of(raw, total)
                .ok_or_else(|| FinanceError::Unavailable("malformed journal".into()))?;
            if journal.id != id {
                return Err(FinanceError::Unavailable("journal id mismatch".into()));
            }
            Ok(Some(journal))
        })
    }
}

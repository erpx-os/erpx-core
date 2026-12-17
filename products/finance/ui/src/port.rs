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
pub struct JournalLine {
    pub account_id: String,
    pub account_code: String,
    pub account_name: String,
    pub description: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalDetail {
    pub journal: Journal,
    pub lines: Vec<JournalLine>,
    pub debit_total: i64,
    pub credit_total: i64,
}

impl JournalDetail {
    pub fn balanced(&self) -> bool {
        !self.lines.is_empty() && self.debit_total == self.credit_total
    }

    pub fn gap_minor(&self) -> i64 {
        (self.debit_total - self.credit_total).abs()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoiceDetail {
    pub invoice: Invoice,
    pub version: i64,
    pub kind: String,
    pub source_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Voided {
    pub id: String,
    pub status: String,
    pub version: i64,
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
    fn get_journal_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JournalDetail>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "journal detail is not available on this connection".into(),
            ))
        })
    }
    fn get_invoice_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<InvoiceDetail>> {
        Box::pin(async move {
            let invoice = self.get_invoice(id).await?;
            Ok(invoice.map(|invoice| InvoiceDetail {
                invoice,
                version: 0,
                kind: String::new(),
                source_type: String::new(),
            }))
        })
    }
    fn void_invoice<'a>(&'a self, id: &'a str, expected_version: i64, key: &'a str) -> Fut<'a, Voided> {
        let _ = (id, expected_version, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "invoice void is not available on this connection".into(),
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

    fn post(
        &self,
        suffix: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, FinanceError> {
        if self.slug.is_empty() {
            return Err(FinanceError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.extend(extra.iter().cloned());
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(|message| FetchError::Transport(message).into_error())?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(
            FetchError::Http {
                status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {status}")),
            }
            .into_error(),
        )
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

    fn invoice_rows(
        &self,
        cursor: Option<&str>,
    ) -> Result<(Vec<Value>, Option<String>), FinanceError> {
        let suffix = format!("/invoices{}", cursor_suffix(cursor));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let rows = rows_of(&data, "items", "invoice")?.clone();
        let next = cursor_of(&data, "invoice")?;
        Ok((rows, next))
    }

    fn invoice_page(&self, cursor: Option<&str>) -> Result<InvoicePage, FinanceError> {
        let (rows, next) = self.invoice_rows(cursor)?;
        let items = rows
            .iter()
            .map(|row| {
                invoice_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed invoice row".into()))
            })
            .collect::<Result<Vec<Invoice>, FinanceError>>()?;
        Ok(InvoicePage {
            items,
            next_cursor: next,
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

fn opt_minor(row: &Value, key: &str) -> Result<i64, FinanceError> {
    match row.get(key) {
        None => Ok(0),
        Some(Value::Number(value)) => match value.as_i64() {
            Some(amount) if amount >= 0 => Ok(amount),
            _ => Err(FinanceError::Unavailable("malformed journal line".into())),
        },
        Some(_) => Err(FinanceError::Unavailable("malformed journal line".into())),
    }
}

fn journal_lines(lines: &[Value]) -> Result<Vec<JournalLine>, FinanceError> {
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let debit_minor = match req_minor(line, "debit_minor") {
            Some(amount) if amount >= 0 => amount,
            _ => return Err(FinanceError::Unavailable("malformed journal line".into())),
        };
        out.push(JournalLine {
            account_id: req_text(line, "account_id").unwrap_or_default(),
            account_code: req_text(line, "code").unwrap_or_default(),
            account_name: req_text(line, "name").unwrap_or_default(),
            description: req_text(line, "description").unwrap_or_default(),
            debit_minor,
            credit_minor: opt_minor(line, "credit_minor")?,
        });
    }
    Ok(out)
}

fn journal_detail_of(data: &Value, id: &str) -> Result<JournalDetail, FinanceError> {
    let raw = data
        .get("journal")
        .ok_or_else(|| FinanceError::Unavailable("missing journal".into()))?;
    let lines = journal_lines(
        data.get("lines")
            .and_then(Value::as_array)
            .ok_or_else(|| FinanceError::Unavailable("missing journal lines".into()))?,
    )?;
    let mut debit_total = 0i64;
    let mut credit_total = 0i64;
    for line in &lines {
        debit_total = debit_total
            .checked_add(line.debit_minor)
            .ok_or_else(|| FinanceError::Unavailable("malformed journal line".into()))?;
        credit_total = credit_total
            .checked_add(line.credit_minor)
            .ok_or_else(|| FinanceError::Unavailable("malformed journal line".into()))?;
    }
    let journal = journal_of(raw, debit_total)
        .ok_or_else(|| FinanceError::Unavailable("malformed journal".into()))?;
    if journal.id != id {
        return Err(FinanceError::Unavailable("journal id mismatch".into()));
    }
    Ok(JournalDetail {
        journal,
        lines,
        debit_total,
        credit_total,
    })
}

fn invoice_detail_of(row: &Value) -> Result<InvoiceDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed invoice row".into());
    let invoice = invoice_of(row).ok_or_else(malformed)?;
    let version = req_minor(row, "version")
        .filter(|value| *value >= 1)
        .ok_or_else(malformed)?;
    let kind = req_text(row, "kind")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    Ok(InvoiceDetail {
        invoice,
        version,
        kind,
        source_type: req_text(row, "source_type").unwrap_or_default(),
    })
}

fn voided_of(data: &Value, id: &str) -> Result<Voided, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed void result".into());
    let voided = Voided {
        id: req_text(data, "id").ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if voided.id != id || voided.status != "voided" {
        return Err(malformed());
    }
    Ok(voided)
}

pub fn command_key(id: &str, expected_version: i64) -> String {
    let raw = format!("finance-invoice-void-{id}-{expected_version}");
    let clean: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '.' | '-') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    if clean.len() > 180 {
        clean[..180].to_owned()
    } else {
        clean
    }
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

    fn get_invoice_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<InvoiceDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(FinanceError::Invalid("invoice id is required".into()));
            }
            let mut seen: Vec<String> = Vec::new();
            let mut cursor: Option<String> = None;
            loop {
                let (rows, next) = self.invoice_rows(cursor.as_deref())?;
                if let Some(found) = rows.iter().find(|row| req_text(row, "id").as_deref() == Some(id)) {
                    return Ok(Some(invoice_detail_of(found)?));
                }
                let Some(next_cursor) = next else {
                    return Ok(None);
                };
                if seen.contains(&next_cursor) {
                    return Err(FinanceError::Unavailable(
                        "invoice list pagination loop".into(),
                    ));
                }
                seen.push(next_cursor.clone());
                cursor = Some(next_cursor);
            }
        })
    }

    fn void_invoice<'a>(&'a self, id: &'a str, expected_version: i64, key: &'a str) -> Fut<'a, Voided> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(FinanceError::Invalid("invoice id is required".into()));
            }
            if expected_version < 1 {
                return Err(FinanceError::Invalid(
                    "refresh the invoice before voiding it".into(),
                ));
            }
            if !(8..=180).contains(&key.len())
                || !key
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
            {
                return Err(FinanceError::Invalid("idempotency key is required".into()));
            }
            let body = serde_json::json!({ "expectedVersion": expected_version }).to_string();
            let suffix = format!("/invoices/{}/void", escape(id));
            let extra = [
                ("content-type".to_owned(), "application/json".to_owned()),
                ("idempotency-key".to_owned(), key.to_owned()),
            ];
            let reply = self.post(&suffix, &body, &extra)?;
            voided_of(&data_of(&reply.body)?, id)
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

    fn get_journal_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JournalDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(FinanceError::Invalid("journal id is required".into()));
            }
            let suffix = format!("/journals/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["JOURNAL_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(journal_detail_of(&data, id)?))
        })
    }
}

#[cfg(test)]
mod detail_tests {
    use super::*;

    fn data(body: &str) -> Value {
        data_of(body).expect("envelope")
    }

    #[test]
    fn parses_lines_totals_and_balance() {
        let body = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"account_id":"cash","code":"1000","name":"Cash","description":"In","debit_minor":10000,"credit_minor":0},{"account_id":"sales","code":"4000","name":"Sales","description":"","debit_minor":0,"credit_minor":10000}]},"context":{}}"#;
        let detail = journal_detail_of(&data(body), "j1").expect("detail");
        assert_eq!(detail.lines.len(), 2);
        assert_eq!(detail.lines[0].account_code, "1000");
        assert_eq!(detail.debit_total, 10_000);
        assert_eq!(detail.credit_total, 10_000);
        assert!(detail.balanced());
        assert_eq!(detail.gap_minor(), 0);
    }

    #[test]
    fn legacy_lines_without_credit_stay_unbalanced() {
        let body = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"debit_minor":10000},{"debit_minor":2345}]},"context":{}}"#;
        let detail = journal_detail_of(&data(body), "j1").expect("detail");
        assert_eq!(detail.journal.total_minor, 12_345);
        assert_eq!(detail.credit_total, 0);
        assert!(!detail.balanced());
        assert_eq!(detail.gap_minor(), 12_345);
    }

    #[test]
    fn negative_credit_is_malformed() {
        let body = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"debit_minor":5,"credit_minor":-1}]},"context":{}}"#;
        assert!(journal_detail_of(&data(body), "j1").is_err());
    }

    #[test]
    fn id_mismatch_is_malformed() {
        let body = r#"{"data":{"journal":{"id":"other","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"debit_minor":5}]},"context":{}}"#;
        assert!(journal_detail_of(&data(body), "j1").is_err());
    }

    #[test]
    fn parses_invoice_detail_row() {
        let body = r#"{"id":"inv1","invoice_number":"INV-1","party_name":"Acme","total_minor":500,"currency":"THB","status":"draft","version":3,"kind":"receivable","source_type":"standalone"}"#;
        let row: Value = serde_json::from_str(body).expect("row");
        let detail = invoice_detail_of(&row).expect("detail");
        assert_eq!(detail.invoice.id, "inv1");
        assert_eq!(detail.version, 3);
        assert_eq!(detail.kind, "receivable");
        assert_eq!(detail.source_type, "standalone");
    }

    #[test]
    fn invoice_detail_without_version_is_malformed() {
        let body = r#"{"id":"inv1","invoice_number":"INV-1","party_name":"Acme","total_minor":500,"currency":"THB","status":"draft","kind":"receivable"}"#;
        let row: Value = serde_json::from_str(body).expect("row");
        assert!(invoice_detail_of(&row).is_err());
    }

    #[test]
    fn parses_voided_result_and_rejects_mismatch() {
        let body = r#"{"data":{"id":"inv1","status":"voided","version":4},"context":{}}"#;
        let voided = voided_of(&data(body), "inv1").expect("voided");
        assert_eq!(voided.version, 4);
        assert!(voided_of(&data(body), "other").is_err());
        let wrong = r#"{"data":{"id":"inv1","status":"draft","version":4},"context":{}}"#;
        assert!(voided_of(&data(wrong), "inv1").is_err());
    }

    #[test]
    fn command_key_is_server_shaped() {
        let key = command_key("inv/1 x", 3);
        assert_eq!(key, "finance-invoice-void-inv-1-x-3");
        assert!((8..=180).contains(&key.len()));
        assert!(key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte)));
    }

    struct Fake {
        status: u16,
        body: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    }

    impl Transport for Fake {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            Err("get is not used here".into())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            self.seen
                .lock()
                .expect("lock")
                .push((url.to_owned(), body.to_owned(), key));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        use std::task::{Context as TaskContext, Poll, Waker};
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn void_posts_expected_version_with_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"inv1","status":"voided","version":4},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = command_key("inv1", 3);
        let voided = run(port.void_invoice("inv1", 3, &key)).expect("voided");
        assert_eq!(voided.status, "voided");
        assert_eq!(voided.version, 4);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/invoices/inv1/void"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":3}"#);
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn void_denied_surfaces_as_unauthorized() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#
                    .to_owned(),
                seen,
            },
        );
        let error = run(port.void_invoice("inv1", 3, &command_key("inv1", 3)))
            .expect_err("denied");
        assert_eq!(error, FinanceError::Unauthorized);
    }

    #[test]
    fn void_rejects_stale_version_before_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: String::new(),
                seen: seen.clone(),
            },
        );
        let error = run(port.void_invoice("inv1", 0, &command_key("inv1", 0)))
            .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
    }
}

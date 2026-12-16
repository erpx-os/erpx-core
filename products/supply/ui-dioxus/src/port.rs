use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rfq {
    pub id: String,
    pub title: String,
    pub status: String,
    pub currency: String,
    pub needed_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bill {
    pub id: String,
    pub reference: String,
    pub supplier: String,
    pub order_number: String,
    pub total_minor: i64,
    pub currency: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqPage {
    pub items: Vec<Rfq>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPage {
    pub items: Vec<Bill>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupplyError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for SupplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SupplyError::Unauthorized => write!(f, "unauthorized"),
            SupplyError::NotFound => write!(f, "not found"),
            SupplyError::Unavailable(message) => write!(f, "unavailable: {message}"),
            SupplyError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for SupplyError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, SupplyError>> + Send + 'a>>;

pub trait SupplyPort: Send + Sync {
    fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage>;
    fn get_rfq<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Rfq>>;
    fn list_bills<'a>(&'a self) -> Fut<'a, BillPage>;
    fn get_bill<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Bill>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpSupplyPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpSupplyPort<T> {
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, SupplyError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, SupplyError> {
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

    fn check_id(&self, id: &str, missing: &str) -> Result<(), SupplyError> {
        if id.is_empty() {
            return Err(SupplyError::Invalid(missing.into()));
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
    fn into_error(self) -> SupplyError {
        match self {
            FetchError::Transport(message) => SupplyError::Unavailable(message),
            FetchError::Invalid(message) => SupplyError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => SupplyError::Unauthorized,
                404 => SupplyError::NotFound,
                400 | 422 => SupplyError::Invalid(message),
                _ => SupplyError::Unavailable(message),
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

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn req_minor(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn rfq_of(row: &Value) -> Option<Rfq> {
    let id = req_text(row, "id")?;
    let title = req_text(row, "title")?;
    if id.is_empty() || title.is_empty() {
        return None;
    }
    Some(Rfq {
        id,
        title,
        status: req_text(row, "status")?,
        currency: req_text(row, "currency")?,
        needed_date: req_text(row, "needed_date")?,
    })
}

fn bill_of(row: &Value) -> Option<Bill> {
    let id = req_text(row, "id")?;
    let reference = req_text(row, "reference")?;
    if id.is_empty() || reference.is_empty() {
        return None;
    }
    Some(Bill {
        id,
        reference,
        supplier: req_text(row, "supplier_name")?,
        order_number: req_text(row, "order_number")?,
        total_minor: req_minor(row, "subtotal_minor")?.checked_add(req_minor(row, "tax_minor")?)?,
        currency: req_text(row, "currency")?,
        state: req_text(row, "status")?,
    })
}

fn array_of<'a>(data: &'a Value, key: &str, label: &str) -> Result<(), SupplyError> {
    match data.get(key) {
        Some(Value::Array(_)) => Ok(()),
        _ => Err(SupplyError::Unavailable(format!("missing {label}"))),
    }
}

fn data_of(body: &str) -> Result<Value, SupplyError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| SupplyError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| SupplyError::Unavailable("missing data envelope".into()))
}

impl<T: Transport + Send + Sync> SupplyPort for HttpSupplyPort<T> {
    fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
        Box::pin(async move {
            let reply = self.get("/procurement-rfqs")?;
            let data = data_of(&reply.body)?;
            let rows = data.get("rfqs").and_then(Value::as_array).ok_or_else(|| {
                SupplyError::Unavailable("missing rfqs in Supply response".into())
            })?;
            let items = rows
                .iter()
                .map(|row| {
                    rfq_of(row).ok_or_else(|| SupplyError::Unavailable("malformed rfq row".into()))
                })
                .collect::<Result<Vec<Rfq>, SupplyError>>()?;
            Ok(RfqPage { items })
        })
    }

    fn get_rfq<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Rfq>> {
        Box::pin(async move {
            self.check_id(id, "rfq id is required")?;
            let suffix = format!("/procurement-rfqs/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["RFQ_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("rfq")
                .filter(|value| value.is_object())
                .ok_or_else(|| SupplyError::Unavailable("missing rfq".into()))?;
            for key in ["lines", "offers", "offerLines", "events", "current"] {
                array_of(&data, key, key)?;
            }
            if !matches!(data.get("sourceBlocked"), Some(Value::Bool(_))) {
                return Err(SupplyError::Unavailable("missing sourceBlocked".into()));
            }
            let rfq =
                rfq_of(raw).ok_or_else(|| SupplyError::Unavailable("malformed rfq row".into()))?;
            if rfq.id != id {
                return Err(SupplyError::Unavailable("rfq id mismatch".into()));
            }
            Ok(Some(rfq))
        })
    }

    fn list_bills<'a>(&'a self) -> Fut<'a, BillPage> {
        Box::pin(async move {
            let reply = self.get("/supplier-bills")?;
            let data = data_of(&reply.body)?;
            let rows = data.as_array().ok_or_else(|| {
                SupplyError::Unavailable("missing bills in Supply response".into())
            })?;
            let items = rows
                .iter()
                .map(|row| {
                    bill_of(row)
                        .ok_or_else(|| SupplyError::Unavailable("malformed bill row".into()))
                })
                .collect::<Result<Vec<Bill>, SupplyError>>()?;
            Ok(BillPage { items })
        })
    }

    fn get_bill<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Bill>> {
        Box::pin(async move {
            self.check_id(id, "bill id is required")?;
            let suffix = format!("/supplier-bills/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPLIER_BILL_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("bill")
                .filter(|value| value.is_object())
                .ok_or_else(|| SupplyError::Unavailable("missing bill".into()))?;
            for key in ["lines", "receipts", "events", "accounts"] {
                array_of(&data, key, key)?;
            }
            for key in ["canReview", "canPrepare"] {
                if !matches!(data.get(key), Some(Value::Bool(_))) {
                    return Err(SupplyError::Unavailable(format!("missing {key}")));
                }
            }
            let bill = bill_of(raw)
                .ok_or_else(|| SupplyError::Unavailable("malformed bill row".into()))?;
            if bill.id != id {
                return Err(SupplyError::Unavailable("bill id mismatch".into()));
            }
            Ok(Some(bill))
        })
    }
}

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

    fn get(&self, suffix: &str) -> Result<TransportResponse, SupplyError> {
        if self.slug.is_empty() {
            return Err(SupplyError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(SupplyError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, SupplyError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(SupplyError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn check_id(&self, id: &str, missing: &str) -> Result<(), SupplyError> {
        if id.is_empty() {
            return Err(SupplyError::Invalid(missing.into()));
        }
        Ok(())
    }
}

fn map_status(status: u16, body: &str) -> SupplyError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => SupplyError::Unauthorized,
        404 => SupplyError::NotFound,
        400 | 422 => SupplyError::Invalid(message),
        _ => SupplyError::Unavailable(message),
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
    let total = minor_of(row, &["subtotal_minor"]).saturating_add(minor_of(row, &["tax_minor"]));
    if total != 0 {
        total
    } else {
        minor_of(row, &["total_minor", "totalMinor"])
    }
}

fn rfq_of(row: &Value) -> Option<Rfq> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(Rfq {
        title: {
            let found = text_of(row, &["title"]);
            if found.is_empty() { id.clone() } else { found }
        },
        id,
        status: text_of(row, &["status", "state"]),
        currency: text_of(row, &["currency"]),
        needed_date: text_of(row, &["needed_date", "neededDate"]),
    })
}

fn bill_of(row: &Value) -> Option<Bill> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(Bill {
        reference: {
            let found = text_of(row, &["reference"]);
            if found.is_empty() { id.clone() } else { found }
        },
        id,
        supplier: text_of(row, &["supplier_name", "supplier_id"]),
        order_number: text_of(row, &["order_number", "order_id"]),
        total_minor: total_of(row),
        currency: text_of(row, &["currency"]),
        state: text_of(row, &["status", "state"]),
    })
}

fn data_of(body: &str) -> Result<Value, SupplyError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| SupplyError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| SupplyError::Unavailable("missing data envelope".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

impl<T: Transport + Send + Sync> SupplyPort for HttpSupplyPort<T> {
    fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
        Box::pin(async move {
            let reply = self.get("/procurement-rfqs")?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("rfqs")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(rfq_of).collect())
                .unwrap_or_default();
            Ok(RfqPage { items })
        })
    }

    fn get_rfq<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Rfq>> {
        Box::pin(async move {
            self.check_id(id, "rfq id is required")?;
            let suffix = format!("/procurement-rfqs/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(rfq_of(nested(&data, "rfq")))
        })
    }

    fn list_bills<'a>(&'a self) -> Fut<'a, BillPage> {
        Box::pin(async move {
            let reply = self.get("/supplier-bills")?;
            let data = data_of(&reply.body)?;
            let rows = match &data {
                Value::Array(rows) => Some(rows),
                _ => data
                    .get("bills")
                    .or_else(|| data.get("items"))
                    .and_then(Value::as_array),
            };
            let items = rows
                .map(|rows| rows.iter().filter_map(bill_of).collect())
                .unwrap_or_default();
            Ok(BillPage { items })
        })
    }

    fn get_bill<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Bill>> {
        Box::pin(async move {
            self.check_id(id, "bill id is required")?;
            let suffix = format!("/supplier-bills/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(bill_of(nested(&data, "bill")))
        })
    }
}

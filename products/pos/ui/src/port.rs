use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sale {
    pub id: String,
    pub number: String,
    pub state: String,
    pub total_minor: i64,
    pub currency: String,
    pub business_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shift {
    pub id: String,
    pub register_name: String,
    pub business_date: String,
    pub state: String,
    pub opening_minor: i64,
    pub expected_minor: Option<i64>,
    pub variance_minor: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalePage {
    pub items: Vec<Sale>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShiftPage {
    pub items: Vec<Shift>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PosError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for PosError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PosError::Unauthorized => write!(f, "unauthorized"),
            PosError::NotFound => write!(f, "not found"),
            PosError::Unavailable(message) => write!(f, "unavailable: {message}"),
            PosError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for PosError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, PosError>> + Send + 'a>>;

pub trait PosPort: Send + Sync {
    fn list_sales<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, SalePage>;
    fn get_sale<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Sale>>;
    fn list_shifts<'a>(&'a self) -> Fut<'a, ShiftPage>;
    fn get_shift<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Shift>>;
}

const CTX_HEADERS: [&str; 9] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
];

pub struct HttpPosPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpPosPort<T> {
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
            if let Some(module) = context.module() {
                out.push((CTX_HEADERS[6].to_owned(), module.to_owned()));
            }
            if let Some(destination) = context.destination() {
                out.push((CTX_HEADERS[7].to_owned(), destination.to_owned()));
            }
            if let Some(proof) = context.proof() {
                out.push((CTX_HEADERS[8].to_owned(), proof.to_owned()));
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
            "{}/api/v1/holdings/{}/pos/workspace{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, PosError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(PosError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn map_status(status: u16, body: &str) -> PosError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => PosError::Unauthorized,
        404 => PosError::NotFound,
        400 | 422 => PosError::Invalid(message),
        _ => PosError::Unavailable(message),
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

fn opt_minor_of(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn sale_of(row: &Value) -> Option<Sale> {
    let id = row.get("id")?.as_str()?.to_owned();
    let number = {
        let found = text_of(row, &["number"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Sale {
        id,
        number,
        state: text_of(row, &["state", "status"]),
        total_minor: minor_of(row, &["total_minor", "totalMinor"]),
        currency: text_of(row, &["currency"]),
        business_date: text_of(row, &["business_date", "businessDate"]),
    })
}

fn shift_of(row: &Value) -> Option<Shift> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(Shift {
        id,
        register_name: text_of(row, &["register_name", "registerName"]),
        business_date: text_of(row, &["business_date", "businessDate"]),
        state: text_of(row, &["state", "status"]),
        opening_minor: minor_of(row, &["opening_minor", "openingMinor"]),
        expected_minor: opt_minor_of(row, "expected_minor")
            .or_else(|| opt_minor_of(row, "expectedMinor")),
        variance_minor: opt_minor_of(row, "variance_minor")
            .or_else(|| opt_minor_of(row, "varianceMinor")),
    })
}

fn data_of(body: &str) -> Result<Value, PosError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PosError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| PosError::Unavailable("missing data envelope".into()))
}

fn rows_of<'a>(value: Option<&'a Value>, label: &str) -> Result<&'a Vec<Value>, PosError> {
    value
        .and_then(Value::as_array)
        .ok_or_else(|| PosError::Unavailable(format!("missing {label} list")))
}

fn sales_of(rows: &[Value]) -> Result<Vec<Sale>, PosError> {
    rows.iter()
        .map(|row| {
            sale_of(row).ok_or_else(|| PosError::Unavailable("malformed sale row".to_owned()))
        })
        .collect()
}

fn shifts_of(rows: &[Value]) -> Result<Vec<Shift>, PosError> {
    rows.iter()
        .map(|row| {
            shift_of(row).ok_or_else(|| PosError::Unavailable("malformed shift row".to_owned()))
        })
        .collect()
}

impl<T: Transport + Send + Sync> PosPort for HttpPosPort<T> {
    fn list_sales<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, SalePage> {
        Box::pin(async move {
            let suffix = match cursor {
                Some(cursor) if !cursor.is_empty() => {
                    format!("?tab=history&cursor={}", escape(cursor))
                }
                _ => "?tab=history".to_owned(),
            };
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let page = data.get("salesPage");
            let rows = match page {
                Some(page) => rows_of(page.get("items"), "sales")?,
                None => rows_of(data.get("sales"), "sales")?,
            };
            let items = sales_of(rows)?;
            Ok(SalePage {
                items,
                next_cursor: page
                    .and_then(|page| page.get("nextCursor"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
    }

    fn get_sale<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Sale>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            let suffix = format!("?sale={}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("sale")
                .ok_or_else(|| PosError::Unavailable("missing sale".to_owned()))?;
            let sale = sale_of(raw)
                .ok_or_else(|| PosError::Unavailable("malformed sale".to_owned()))?;
            if sale.id != id {
                return Err(PosError::Unavailable("sale id mismatch".to_owned()));
            }
            Ok(Some(sale))
        })
    }

    fn list_shifts<'a>(&'a self) -> Fut<'a, ShiftPage> {
        Box::pin(async move {
            let reply = self.get("?tab=shifts")?;
            let data = data_of(&reply.body)?;
            let items = shifts_of(rows_of(data.get("shifts"), "shifts")?)?;
            Ok(ShiftPage {
                items,
                next_cursor: None,
            })
        })
    }

    fn get_shift<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Shift>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PosError::Invalid("shift id is required".into()));
            }
            let page = self.list_shifts().await?;
            Ok(page.items.into_iter().find(|shift| shift.id == id))
        })
    }
}

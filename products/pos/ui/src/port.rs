use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use erpx_client::wire::{command_key, error_message, escape, valid_command_key};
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
    pub register_id: String,
    pub register_name: String,
    pub business_date: String,
    pub state: String,
    pub opening_minor: i64,
    pub counted_minor: Option<i64>,
    pub expected_minor: Option<i64>,
    pub variance_minor: Option<i64>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Register {
    pub id: String,
    pub name: String,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashMovement {
    pub id: String,
    pub shift_id: String,
    pub amount_minor: i64,
    pub reason: String,
    pub approved: bool,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalePage {
    pub items: Vec<Sale>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub fulfillment_state: String,
    pub name: String,
    pub quantity_milli: i64,
    pub returned_milli: i64,
    pub price_minor: i64,
    pub discount_minor: i64,
    pub subtotal_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pay {
    pub state: String,
    pub method: String,
    pub amount_minor: i64,
    pub refunded_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refund {
    pub id: String,
    pub sale_id: String,
    pub state: String,
    pub amount_minor: i64,
    pub currency: String,
    pub reason: String,
    pub created_at: i64,
    pub version: i64,
    pub lines: Vec<(String, i64, bool)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub sale: Sale,
    pub lines: Vec<Line>,
    pub payments: Vec<Pay>,
    pub shifts: Vec<Shift>,
    pub version: i64,
    pub can_sell: bool,
    pub can_approve: bool,
    pub refunds: Vec<Refund>,
    pub refunds_known: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShiftPage {
    pub items: Vec<Shift>,
    pub next_cursor: Option<String>,
    pub registers: Vec<Register>,
    pub movements: Vec<CashMovement>,
    pub can_sell: bool,
    pub can_approve: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KitchenItem {
    pub id: String,
    pub state: String,
    pub station: String,
    pub product_name: String,
    pub sale_numbers: String,
    pub note: String,
    pub modifiers_json: String,
    pub quantity_milli: i64,
    pub business_date: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KitchenPage {
    pub items: Vec<KitchenItem>,
    pub can_sell: bool,
    pub can_kitchen: bool,
    pub can_approve: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PosError {
    Unauthorized,
    Forbidden,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for PosError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PosError::Unauthorized => write!(f, "unauthorized"),
            PosError::Forbidden => write!(f, "forbidden"),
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
    fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Ticket detail read is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn create_sale<'a>(
        &'a self,
        shift: &'a str,
        guests: i64,
        service_mode: &'a str,
        currency: Option<&'a str>,
        nonce: &'a str,
    ) -> Fut<'a, String> {
        let _ = (shift, guests, service_mode, currency, nonce);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Creating a sale is not available on this connection.".to_owned(),
            ))
        })
    }
    fn add_line<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        product: &'a str,
        quantity_milli: i64,
        discount_minor: i64,
        note: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (sale, version, product, quantity_milli, discount_minor, note);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Adding a line is not available on this connection.".to_owned(),
            ))
        })
    }
    fn set_line_qty<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        line: &'a str,
        quantity_milli: i64,
        discount_minor: i64,
    ) -> Fut<'a, ()> {
        let _ = (sale, version, line, quantity_milli, discount_minor);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Quantity saving is not available on this connection.".to_owned(),
            ))
        })
    }
    fn complete_sale<'a>(&'a self, sale: &'a str, version: i64) -> Fut<'a, ()> {
        let _ = (sale, version);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Sale completion is not available on this connection.".to_owned(),
            ))
        })
    }
    fn hold_sale<'a>(&'a self, sale: &'a str, version: i64) -> Fut<'a, ()> {
        let _ = (sale, version);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Holding the sale is not available on this connection.".to_owned(),
            ))
        })
    }
    fn resume_sale<'a>(&'a self, sale: &'a str, version: i64) -> Fut<'a, ()> {
        let _ = (sale, version);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Resuming the sale is not available on this connection.".to_owned(),
            ))
        })
    }
    fn record_cash_payment<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        amount_minor: i64,
    ) -> Fut<'a, ()> {
        let _ = (sale, version, amount_minor);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Cash payment is not available on this connection.".to_owned(),
            ))
        })
    }
    fn remove_line<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        line: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (sale, version, line);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Line removal is not available on this connection.".to_owned(),
            ))
        })
    }
    fn search_sales<'a>(&'a self, _query: &'a str) -> Fut<'a, SalePage> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Receipt search is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn request_return<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        reason: &'a str,
        lines: &'a [(String, i64, bool)],
        payout_shift: Option<&'a str>,
        nonce: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (sale, version, reason, lines, payout_shift, nonce);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Return requests are not available on this connection.".to_owned(),
            ))
        })
    }
    fn approve_refund<'a>(
        &'a self,
        refund: &'a str,
        version: i64,
        reason: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (refund, version, reason);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Refund approval is not available on this connection.".to_owned(),
            ))
        })
    }
    fn reject_refund<'a>(
        &'a self,
        refund: &'a str,
        version: i64,
        reason: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (refund, version, reason);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Refund rejection is not available on this connection.".to_owned(),
            ))
        })
    }
    fn list_kitchen<'a>(&'a self) -> Fut<'a, KitchenPage> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Kitchen queue is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn transition_kitchen<'a>(
        &'a self,
        id: &'a str,
        version: i64,
        state: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (id, version, state);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Kitchen updates are not available on this connection.".to_owned(),
            ))
        })
    }
    fn cancel_kitchen<'a>(&'a self, id: &'a str, version: i64, reason: &'a str) -> Fut<'a, ()> {
        let _ = (id, version, reason);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Kitchen cancellation is not available on this connection.".to_owned(),
            ))
        })
    }
    fn open_shift<'a>(&'a self, register: &'a str, opening_minor: i64) -> Fut<'a, String> {
        let _ = (register, opening_minor);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Opening a cash session is not available on this connection.".to_owned(),
            ))
        })
    }
    fn close_shift<'a>(&'a self, id: &'a str, version: i64, counted_minor: i64) -> Fut<'a, ()> {
        let _ = (id, version, counted_minor);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Closing the cash session is not available on this connection.".to_owned(),
            ))
        })
    }
    fn review_shift<'a>(&'a self, id: &'a str, version: i64, reason: &'a str) -> Fut<'a, ()> {
        let _ = (id, version, reason);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Shift review is not available on this connection.".to_owned(),
            ))
        })
    }
    fn create_cash_movement<'a>(
        &'a self,
        shift: &'a str,
        version: i64,
        amount_minor: i64,
        reason: &'a str,
    ) -> Fut<'a, String> {
        let _ = (shift, version, amount_minor, reason);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Cash movements are not available on this connection.".to_owned(),
            ))
        })
    }
    fn approve_cash_movement<'a>(
        &'a self,
        shift: &'a str,
        version: i64,
        movement: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (shift, version, movement);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Cash approval is not available on this connection.".to_owned(),
            ))
        })
    }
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

    fn cmd_url(&self, operation: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/commands/{}",
            self.base,
            escape(&self.slug),
            escape(operation)
        )
    }

    fn post_cmd(
        &self,
        operation: &str,
        body: &Value,
        key: &str,
    ) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        if !valid_command_key(key) {
            return Err(PosError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.cmd_url(operation), &headers, &body.to_string())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn cash_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/cash/create",
            self.base,
            escape(&self.slug)
        )
    }

    fn post_cash(
        &self,
        body: &Value,
        key: &str,
    ) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        if !valid_command_key(key) {
            return Err(PosError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.cash_url(), &headers, &body.to_string())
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

    fn front_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/front-workspace{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get_front(&self, suffix: &str) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.front_url(suffix), &self.send_headers())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn refunds_of(&self, sale: &str) -> Result<Vec<Refund>, PosError> {
        let suffix = format!("?sale={}", escape(sale));
        let reply = self.get_front(&suffix)?;
        let data = data_of(&reply.body)?;
        let mut out = Vec::new();
        for row in rows_of(data.get("refunds"), "refunds")? {
            let refund = refund_of(row)
                .ok_or_else(|| PosError::Unavailable("malformed refund".to_owned()))?;
            if refund.sale_id != sale {
                return Err(PosError::Unavailable("refund sale mismatch".to_owned()));
            }
            out.push(refund);
        }
        Ok(out)
    }
}

fn map_status(status: u16, body: &str) -> PosError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 => PosError::Unauthorized,
        403 => PosError::Forbidden,
        404 => PosError::NotFound,
        400 | 422 => PosError::Invalid(message),
        _ => PosError::Unavailable(message),
    }
}

fn line_of(row: &Value) -> Option<Line> {
    let id = row.get("id")?.as_str()?.to_owned();
    if id.is_empty() {
        return None;
    }
    let name = text_of(row, &["name"]);
    Some(Line {
        id: id.clone(),
        fulfillment_state: text_of(row, &["fulfillment_state", "fulfillmentState"]),
        name: if name.is_empty() {
            text_of(row, &["product_id", "productId"])
        } else {
            name
        },
        quantity_milli: minor_of(row, &["quantity_milli", "quantityMilli"]),
        returned_milli: minor_of(row, &["returned_milli", "returnedMilli"]),
        price_minor: minor_of(row, &["price_minor", "priceMinor"]),
        discount_minor: minor_of(row, &["discount_minor", "discountMinor"]),
        subtotal_minor: minor_of(row, &["subtotal_minor", "subtotalMinor"]),
    })
}

fn refund_of(row: &Value) -> Option<Refund> {
    let id = row.get("id")?.as_str()?.to_owned();
    let sale_id = text_of(row, &["sale_id", "saleId"]);
    let state = text_of(row, &["state", "status"]);
    if id.is_empty() || sale_id.is_empty() || state.is_empty() {
        return None;
    }
    let mut lines = Vec::new();
    if let Some(raw) = row
        .get("lines_json")
        .and_then(Value::as_str)
        .or_else(|| row.get("linesJson").and_then(Value::as_str))
    {
        if let Ok(Value::Array(parts)) = serde_json::from_str::<Value>(raw) {
            for part in &parts {
                let line_id = text_of(part, &["lineId", "line_id"]);
                let quantity = minor_of(part, &["quantityMilli", "quantity_milli"]);
                if line_id.is_empty() || quantity < 1 {
                    continue;
                }
                let restock = part
                    .get("restock")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                lines.push((line_id, quantity, restock));
            }
        }
    }
    Some(Refund {
        id,
        sale_id,
        state,
        amount_minor: minor_of(row, &["amount_minor", "amountMinor"]),
        currency: text_of(row, &["currency"]),
        reason: text_of(row, &["reason"]),
        created_at: minor_of(row, &["created_at", "createdAt"]),
        version: minor_of(row, &["version"]),
        lines,
    })
}

fn pay_of(row: &Value) -> Option<Pay> {
    if !row.is_object() {
        return None;
    }
    Some(Pay {
        state: text_of(row, &["state", "status"]),
        method: text_of(row, &["method"]),
        amount_minor: minor_of(row, &["amount_minor", "amountMinor"]),
        refunded_minor: minor_of(row, &["refunded_minor", "refundedMinor"]),
    })
}

fn kitchen_of(row: &Value) -> Option<KitchenItem> {
    let id = row.get("id")?.as_str()?.to_owned();
    let state = text_of(row, &["state", "status"]);
    if id.is_empty() || state.is_empty() {
        return None;
    }
    let name = text_of(row, &["product_name", "productName"]);
    Some(KitchenItem {
        id: id.clone(),
        state,
        station: text_of(row, &["station"]),
        product_name: if name.is_empty() {
            text_of(row, &["product_id", "productId"])
        } else {
            name
        },
        sale_numbers: text_of(row, &["sale_numbers", "saleNumbers"]),
        note: text_of(row, &["note"]),
        modifiers_json: text_of(row, &["modifiers_json", "modifiersJson"]),
        quantity_milli: minor_of(row, &["quantity_milli", "quantityMilli"]),
        business_date: text_of(row, &["business_date", "businessDate"]),
        version: minor_of(row, &["version"]),
    })
}

fn perm_of(data: &Value, key: &str) -> bool {
    data.get("permissions")
        .and_then(|permissions| permissions.get(key))
        .and_then(Value::as_bool)
        .unwrap_or(false)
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
        register_id: text_of(row, &["register_id", "registerId"]),
        register_name: text_of(row, &["register_name", "registerName"]),
        business_date: text_of(row, &["business_date", "businessDate"]),
        state: text_of(row, &["state", "status"]),
        opening_minor: minor_of(row, &["opening_minor", "openingMinor"]),
        counted_minor: opt_minor_of(row, "counted_minor")
            .or_else(|| opt_minor_of(row, "countedMinor")),
        expected_minor: opt_minor_of(row, "expected_minor")
            .or_else(|| opt_minor_of(row, "expectedMinor")),
        variance_minor: opt_minor_of(row, "variance_minor")
            .or_else(|| opt_minor_of(row, "varianceMinor")),
        version: minor_of(row, &["version"]),
    })
}

fn register_of(row: &Value) -> Option<Register> {
    let id = row.get("id")?.as_str()?.to_owned();
    if id.is_empty() {
        return None;
    }
    let name = text_of(row, &["name"]);
    Some(Register {
        id: id.clone(),
        name: if name.is_empty() { id } else { name },
        active: row
            .get("active")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn movement_of(row: &Value) -> Option<CashMovement> {
    let id = row.get("id")?.as_str()?.to_owned();
    let shift_id = text_of(row, &["shift_id", "shiftId"]);
    if id.is_empty() || shift_id.is_empty() {
        return None;
    }
    Some(CashMovement {
        id,
        shift_id,
        amount_minor: minor_of(row, &["amount_minor", "amountMinor"]),
        reason: text_of(row, &["reason"]),
        approved: !text_of(row, &["approved_by", "approvedBy"]).trim().is_empty(),
        created_at: minor_of(row, &["created_at", "createdAt"]),
    })
}

fn registers_of(data: &Value) -> Result<Vec<Register>, PosError> {
    match data.get("registers") {
        None => Ok(Vec::new()),
        Some(_) => {
            let mut out = Vec::new();
            for row in rows_of(data.get("registers"), "registers")? {
                out.push(
                    register_of(row)
                        .ok_or_else(|| PosError::Unavailable("malformed register".to_owned()))?,
                );
            }
            Ok(out)
        }
    }
}

fn movements_of(data: &Value) -> Result<Vec<CashMovement>, PosError> {
    match data.get("cashMovements") {
        None => Ok(Vec::new()),
        Some(_) => {
            let mut out = Vec::new();
            for row in rows_of(data.get("cashMovements"), "cashMovements")? {
                out.push(
                    movement_of(row).ok_or_else(|| {
                        PosError::Unavailable("malformed cash movement".to_owned())
                    })?,
                );
            }
            Ok(out)
        }
    }
}

fn data_of(body: &str) -> Result<Value, PosError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PosError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| PosError::Unavailable("missing data envelope".into()))
}

fn sale_receipt(body: &str, sale: &str, version: i64) -> Result<(), PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    let found = data.get("version").and_then(Value::as_i64);
    if id == sale && found == version.checked_add(1) {
        return Ok(());
    }
    Err(PosError::Unavailable("sale receipt mismatch".to_owned()))
}

fn valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if value.chars().count() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            *byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    })
}

fn create_receipt(
    body: &str,
    shift: &str,
    guests: i64,
    service_mode: &str,
    currency: Option<&str>,
    nonce: &str,
) -> Result<String, PosError> {
    let data = data_of(body)?;
    let mismatch = || PosError::Unavailable("sale creation receipt mismatch".to_owned());
    if !data.is_object() {
        return Err(mismatch());
    }
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if !valid_uuid(id) {
        return Err(mismatch());
    }
    if data.get("version").is_some_and(|found| found.as_i64() != Some(1)) {
        return Err(mismatch());
    }
    for key in ["state", "status"] {
        if let Some(found) = data.get(key) {
            if found.as_str() != Some("open") {
                return Err(mismatch());
            }
        }
    }
    for key in ["shiftId", "shift_id"] {
        if let Some(found) = data.get(key) {
            if found.as_str() != Some(shift) {
                return Err(mismatch());
            }
        }
    }
    if let Some(found) = data.get("guests") {
        if found.as_i64() != Some(guests) {
            return Err(mismatch());
        }
    }
    for key in ["serviceMode", "service_mode"] {
        if let Some(found) = data.get(key) {
            if found.as_str() != Some(service_mode) {
                return Err(mismatch());
            }
        }
    }
    if let Some(found) = data.get("currency") {
        let echoed = found.as_str().unwrap_or_default();
        let accepted = match currency {
            Some(code) => echoed == code,
            None => {
                echoed.chars().count() == 3
                    && echoed.bytes().all(|byte| byte.is_ascii_uppercase())
            }
        };
        if !accepted {
            return Err(mismatch());
        }
    }
    for key in ["nonce", "idempotencyKey", "idempotency_key", "idempotency-key"] {
        if let Some(found) = data.get(key) {
            if found.as_str() != Some(nonce) {
                return Err(mismatch());
            }
        }
    }
    for key in ["saleId", "sale_id"] {
        if let Some(found) = data.get(key) {
            if found.as_str() != Some(id) {
                return Err(mismatch());
            }
        }
    }
    Ok(id.to_owned())
}

fn open_receipt(body: &str) -> Result<String, PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if id.is_empty() {
        return Err(PosError::Unavailable("cash session receipt mismatch".to_owned()));
    }
    Ok(id.to_owned())
}

fn complete_receipt(body: &str, sale: &str, version: i64) -> Result<(), PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    let state = data.get("state").and_then(Value::as_str).unwrap_or_default();
    let found = data.get("version").and_then(Value::as_i64);
    if id == sale
        && state == "completed"
        && (found == version.checked_add(1) || found == Some(version))
    {
        return Ok(());
    }
    Err(PosError::Unavailable("completion receipt mismatch".to_owned()))
}

fn payment_receipt(body: &str, sale: &str, version: i64) -> Result<(), PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    let sale_id = data.get("saleId").and_then(Value::as_str).unwrap_or_default();
    let found = data.get("version").and_then(Value::as_i64);
    if !id.is_empty() && sale_id == sale && found == version.checked_add(1) {
        return Ok(());
    }
    Err(PosError::Unavailable("payment receipt mismatch".to_owned()))
}

fn refund_receipt(body: &str) -> Result<(), PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if id.is_empty() {
        return Err(PosError::Unavailable("refund receipt mismatch".to_owned()));
    }
    Ok(())
}

fn refund_approve_receipt(body: &str, refund: &str, version: i64) -> Result<(), PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    let found = data.get("version").and_then(Value::as_i64);
    if id == refund && found == version.checked_add(1) {
        return Ok(());
    }
    Err(PosError::Unavailable("refund approval receipt mismatch".to_owned()))
}

fn refund_reject_receipt(body: &str, refund: &str) -> Result<(), PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if id == refund {
        return Ok(());
    }
    Err(PosError::Unavailable("refund rejection receipt mismatch".to_owned()))
}

fn refund_review_body(refund: &str, version: i64, reason: &str) -> Result<Value, PosError> {
    if refund.is_empty() {
        return Err(PosError::Invalid("refund id is required".into()));
    }
    if version < 1 {
        return Err(PosError::Invalid("refund version is required".into()));
    }
    let reason = reason.trim();
    if !(3..=1000).contains(&reason.chars().count()) {
        return Err(PosError::Invalid(
            "Enter a reason between 3 and 1000 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "id": refund,
        "expectedVersion": version,
        "reason": reason
    }))
}

fn kitchen_receipt(body: &str, id: &str, version: i64, target: &str) -> Result<(), PosError> {
    let data = data_of(body)?;
    let found_id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    let state = data.get("state").and_then(Value::as_str).unwrap_or_default();
    let found = data.get("version").and_then(Value::as_i64);
    if found_id == id && state == target && found == version.checked_add(1) {
        return Ok(());
    }
    Err(PosError::Unavailable("kitchen receipt mismatch".to_owned()))
}

fn rows_of<'a>(value: Option<&'a Value>, label: &str) -> Result<&'a Vec<Value>, PosError> {
    value
        .and_then(Value::as_array)
        .ok_or_else(|| PosError::Unavailable(format!("missing {label} list")))
}

fn sales_page_of(body: &str) -> Result<SalePage, PosError> {
    let data = data_of(body)?;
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
            sales_page_of(&reply.body)
        })
    }

    fn search_sales<'a>(&'a self, query: &'a str) -> Fut<'a, SalePage> {
        Box::pin(async move {
            let query = query.trim();
            if query.is_empty() {
                return Err(PosError::Invalid(
                    "Enter a receipt number to look up.".into(),
                ));
            }
            if query.chars().count() > 100 {
                return Err(PosError::Invalid("Review the receipt number.".into()));
            }
            let suffix = format!("?tab=history&q={}", escape(query));
            let reply = self.get(&suffix)?;
            sales_page_of(&reply.body)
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
                registers: registers_of(&data)?,
                movements: movements_of(&data)?,
                can_sell: perm_of(&data, "pos.sell"),
                can_approve: perm_of(&data, "pos.approve"),
            })
        })
    }

    fn get_shift<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Shift>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PosError::Invalid("shift id is required".into()));
            }
            let suffix = format!("?tab=shifts&shift={}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let items = shifts_of(rows_of(data.get("shifts"), "shifts")?)?;
            match items.as_slice() {
                [shift] if shift.id == id => Ok(Some(shift.clone())),
                [] => Err(PosError::Unavailable("missing shift".to_owned())),
                [_] => Err(PosError::Unavailable("missing shift".to_owned())),
                _ => Err(PosError::Unavailable("duplicate shift".to_owned())),
            }
        })
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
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
            let version = minor_of(raw, &["version"]);
            let mut lines = Vec::new();
            for row in rows_of(data.get("lines"), "lines")? {
                lines.push(
                    line_of(row)
                        .ok_or_else(|| PosError::Unavailable("malformed sale line".to_owned()))?,
                );
            }
            let mut payments = Vec::new();
            for row in rows_of(data.get("payments"), "payments")? {
                payments.push(
                    pay_of(row)
                        .ok_or_else(|| PosError::Unavailable("malformed payment".to_owned()))?,
                );
            }
            let mut shifts = Vec::new();
            for row in rows_of(data.get("shifts"), "shifts")? {
                shifts.push(
                    shift_of(row)
                        .ok_or_else(|| PosError::Unavailable("malformed shift".to_owned()))?,
                );
            }
            let can_sell = perm_of(&data, "pos.sell");
            let can_approve = perm_of(&data, "pos.approve");
            let (refunds, refunds_known) = match self.refunds_of(id) {
                Ok(found) => (found, true),
                Err(_) => (Vec::new(), false),
            };
            Ok(Some(Ticket {
                sale,
                lines,
                payments,
                shifts,
                version,
                can_sell,
                can_approve,
                refunds,
                refunds_known,
            }))
        })
    }

    fn create_sale<'a>(
        &'a self,
        shift: &'a str,
        guests: i64,
        service_mode: &'a str,
        currency: Option<&'a str>,
        nonce: &'a str,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            if shift.is_empty() || shift.chars().count() > 200 {
                return Err(PosError::Invalid("shift id is required".into()));
            }
            if !(1..=100).contains(&guests) {
                return Err(PosError::Invalid(
                    "Choose between 1 and 100 guests.".into(),
                ));
            }
            if !matches!(service_mode, "retail" | "dine_in" | "takeaway") {
                return Err(PosError::Invalid(
                    "Mode does not match the sales point.".into(),
                ));
            }
            let currency_ok = match currency {
                None => true,
                Some(code) => {
                    code.chars().count() == 3
                        && code.bytes().all(|byte| byte.is_ascii_uppercase())
                }
            };
            if !currency_ok {
                return Err(PosError::Invalid("Review the POS currency.".into()));
            }
            if nonce.is_empty() || nonce.bytes().any(|byte| byte <= b' ' || byte == 0x7f) {
                return Err(PosError::Invalid("Review the sale reference.".into()));
            }
            let mut body = serde_json::json!({
                "shiftId": shift,
                "guests": guests,
                "serviceMode": service_mode
            });
            if let Some(code) = currency {
                body["currency"] = Value::String(code.to_owned());
            }
            let reply = self.post_cmd("sale.create", &body, nonce)?;
            create_receipt(&reply.body, shift, guests, service_mode, currency, nonce)
        })
    }

    fn add_line<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        product: &'a str,
        quantity_milli: i64,
        discount_minor: i64,
        note: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if product.is_empty() || product.chars().count() > 200 {
                return Err(PosError::Invalid("product id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            if !(1..=999_999_999).contains(&quantity_milli) {
                return Err(PosError::Invalid("Review the line quantity.".into()));
            }
            if !(0..=99_999_999_999).contains(&discount_minor) {
                return Err(PosError::Invalid("Review the line discount.".into()));
            }
            if note.chars().count() > 500 {
                return Err(PosError::Invalid("Review the line note.".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "productId": product,
                "quantityMilli": quantity_milli,
                "discountMinor": discount_minor,
                "note": note
            });
            let version_text = version.to_string();
            let quantity_text = quantity_milli.to_string();
            let discount_text = discount_minor.to_string();
            let key = command_key(
                "pos.sale.add",
                &[sale, &version_text, product, &quantity_text, &discount_text, note],
            );
            let reply = self.post_cmd("sale.add", &body, &key)?;
            sale_receipt(&reply.body, sale, version)?;
            Ok(())
        })
    }

    fn set_line_qty<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        line: &'a str,
        quantity_milli: i64,
        discount_minor: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if line.is_empty() {
                return Err(PosError::Invalid("sale line id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            if !(1..=999_999_999).contains(&quantity_milli) {
                return Err(PosError::Invalid("Review the line quantity.".into()));
            }
            if !(0..=99_999_999_999).contains(&discount_minor) {
                return Err(PosError::Invalid("Review the line discount.".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "lineId": line,
                "quantityMilli": quantity_milli,
                "discountMinor": discount_minor,
                "note": ""
            });
            let version_text = version.to_string();
            let quantity_text = quantity_milli.to_string();
            let discount_text = discount_minor.to_string();
            let key = command_key(
                "pos.sale.update_line",
                &[sale, line, &version_text, &quantity_text, &discount_text],
            );
            let reply = self.post_cmd("sale.update_line", &body, &key)?;
            sale_receipt(&reply.body, sale, version)?;
            Ok(())
        })
    }

    fn complete_sale<'a>(&'a self, sale: &'a str, version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version
            });
            let version_text = version.to_string();
            let key = command_key("pos.sale.complete", &[sale, &version_text]);
            let reply = self.post_cmd("sale.complete", &body, &key)?;
            complete_receipt(&reply.body, sale, version)?;
            Ok(())
        })
    }

    fn hold_sale<'a>(&'a self, sale: &'a str, version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version
            });
            let version_text = version.to_string();
            let key = command_key("pos.sale.hold", &[sale, &version_text]);
            let reply = self.post_cmd("sale.hold", &body, &key)?;
            sale_receipt(&reply.body, sale, version)?;
            Ok(())
        })
    }

    fn resume_sale<'a>(&'a self, sale: &'a str, version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version
            });
            let version_text = version.to_string();
            let key = command_key("pos.sale.resume", &[sale, &version_text]);
            let reply = self.post_cmd("sale.resume", &body, &key)?;
            sale_receipt(&reply.body, sale, version)?;
            Ok(())
        })
    }

    fn record_cash_payment<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        amount_minor: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            if !(1..=99_999_999_999).contains(&amount_minor) {
                return Err(PosError::Invalid("Review the payment amount.".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "method": "cash",
                "amountMinor": amount_minor,
                "tenderedMinor": amount_minor,
                "reference": ""
            });
            let version_text = version.to_string();
            let amount_text = amount_minor.to_string();
            let key = command_key("pos.payment.create", &[sale, &version_text, &amount_text]);
            let reply = self.post_cmd("payment.create", &body, &key)?;
            payment_receipt(&reply.body, sale, version)?;
            Ok(())
        })
    }

    fn remove_line<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        line: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if line.is_empty() {
                return Err(PosError::Invalid("sale line id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "lineId": line
            });
            let version_text = version.to_string();
            let key = command_key("pos.sale.remove", &[sale, line, &version_text]);
            let reply = self.post_cmd("sale.remove", &body, &key)?;
            sale_receipt(&reply.body, sale, version)?;
            Ok(())
        })
    }

    fn request_return<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        reason: &'a str,
        lines: &'a [(String, i64, bool)],
        payout_shift: Option<&'a str>,
        nonce: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            let reason = reason.trim();
            if !(3..=1000).contains(&reason.chars().count()) {
                return Err(PosError::Invalid(
                    "Enter a reason between 3 and 1000 characters.".into(),
                ));
            }
            if lines.is_empty() || lines.len() > 100 {
                return Err(PosError::Invalid("Select an item to return.".into()));
            }
            if nonce.is_empty() || nonce.bytes().any(|byte| byte <= b' ' || byte == 0x7f) {
                return Err(PosError::Invalid("Review the return reference.".into()));
            }
            let mut seen: Vec<&str> = Vec::new();
            let mut wire = Vec::new();
            for (line, quantity, restock) in lines {
                if line.is_empty() || seen.contains(&line.as_str()) {
                    return Err(PosError::Invalid("Review the items to return.".into()));
                }
                if !(1..=999_999_999).contains(quantity) {
                    return Err(PosError::Invalid("Review the return quantities.".into()));
                }
                seen.push(line);
                wire.push(serde_json::json!({
                    "lineId": line,
                    "quantityMilli": quantity,
                    "restock": restock
                }));
            }
            let mut body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "reason": reason,
                "lines": wire
            });
            if let Some(shift) = payout_shift {
                if shift.is_empty() {
                    return Err(PosError::Invalid(
                        "Choose a cash session for the payout.".into(),
                    ));
                }
                body["payoutShiftId"] = Value::String(shift.to_owned());
            }
            let reply = self.post_cmd("refund.request", &body, nonce)?;
            refund_receipt(&reply.body)?;
            Ok(())
        })
    }

    fn approve_refund<'a>(
        &'a self,
        refund: &'a str,
        version: i64,
        reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let body = refund_review_body(refund, version, reason)?;
            let reason = reason.trim();
            let version_text = version.to_string();
            let key = command_key("pos.refund.approve", &[refund, &version_text, reason]);
            let reply = self.post_cmd("refund.approve", &body, &key)?;
            refund_approve_receipt(&reply.body, refund, version)?;
            Ok(())
        })
    }

    fn reject_refund<'a>(
        &'a self,
        refund: &'a str,
        version: i64,
        reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let body = refund_review_body(refund, version, reason)?;
            let reason = reason.trim();
            let version_text = version.to_string();
            let key = command_key("pos.refund.reject", &[refund, &version_text, reason]);
            let reply = self.post_cmd("refund.reject", &body, &key)?;
            refund_reject_receipt(&reply.body, refund)?;
            Ok(())
        })
    }

    fn list_kitchen<'a>(&'a self) -> Fut<'a, KitchenPage> {
        Box::pin(async move {
            let reply = self.get_front("?tab=kitchen")?;
            let data = data_of(&reply.body)?;
            let mut items = Vec::new();
            for row in rows_of(data.get("kitchen"), "kitchen")? {
                items.push(
                    kitchen_of(row).ok_or_else(|| {
                        PosError::Unavailable("malformed kitchen row".to_owned())
                    })?,
                );
            }
            Ok(KitchenPage {
                items,
                can_sell: perm_of(&data, "pos.sell"),
                can_kitchen: perm_of(&data, "pos.kitchen"),
                can_approve: perm_of(&data, "pos.approve"),
            })
        })
    }

    fn transition_kitchen<'a>(
        &'a self,
        id: &'a str,
        version: i64,
        state: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PosError::Invalid("kitchen item id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid(
                    "kitchen item version is required".into(),
                ));
            }
            let (operation, target) = match state {
                "draft" => ("kitchen.send", "queued"),
                "queued" => ("kitchen.start", "preparing"),
                "preparing" => ("kitchen.ready", "ready"),
                "ready" => ("kitchen.deliver", "delivered"),
                _ => {
                    return Err(PosError::Invalid(
                        "Review the kitchen item status.".into(),
                    ));
                }
            };
            let body = serde_json::json!({
                "id": id,
                "expectedVersion": version
            });
            let version_text = version.to_string();
            let namespace = format!("pos.{operation}");
            let key = command_key(&namespace, &[id, &version_text]);
            let reply = self.post_cmd(operation, &body, &key)?;
            kitchen_receipt(&reply.body, id, version, target)?;
            Ok(())
        })
    }

    fn cancel_kitchen<'a>(&'a self, id: &'a str, version: i64, reason: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PosError::Invalid("kitchen item id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid(
                    "kitchen item version is required".into(),
                ));
            }
            let reason = reason.trim();
            if !(3..=500).contains(&reason.chars().count()) {
                return Err(PosError::Invalid(
                    "Enter a reason between 3 and 500 characters.".into(),
                ));
            }
            let body = serde_json::json!({
                "id": id,
                "expectedVersion": version,
                "reason": reason
            });
            let version_text = version.to_string();
            let key = command_key("pos.kitchen.cancel", &[id, &version_text, reason]);
            let reply = self.post_cmd("kitchen.cancel", &body, &key)?;
            kitchen_receipt(&reply.body, id, version, "cancelled")?;
            Ok(())
        })
    }

    fn open_shift<'a>(&'a self, register: &'a str, opening_minor: i64) -> Fut<'a, String> {
        Box::pin(async move {
            if register.is_empty() {
                return Err(PosError::Invalid("register id is required".into()));
            }
            if !(0..=99_999_999_999).contains(&opening_minor) {
                return Err(PosError::Invalid("Review the opening cash.".into()));
            }
            let body = serde_json::json!({
                "registerId": register,
                "openingMinor": opening_minor
            });
            let opening_text = opening_minor.to_string();
            let key = command_key("pos.shift.open", &[register, &opening_text]);
            let reply = self.post_cmd("shift.open", &body, &key)?;
            open_receipt(&reply.body)
        })
    }

    fn close_shift<'a>(&'a self, id: &'a str, version: i64, counted_minor: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PosError::Invalid("shift id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("shift version is required".into()));
            }
            if !(0..=99_999_999_999).contains(&counted_minor) {
                return Err(PosError::Invalid("Review the counted cash.".into()));
            }
            let body = serde_json::json!({
                "id": id,
                "expectedVersion": version,
                "countedMinor": counted_minor
            });
            let version_text = version.to_string();
            let counted_text = counted_minor.to_string();
            let key = command_key("pos.shift.close", &[id, &version_text, &counted_text]);
            let reply = self.post_cmd("shift.close", &body, &key)?;
            sale_receipt(&reply.body, id, version)?;
            Ok(())
        })
    }

    fn review_shift<'a>(&'a self, id: &'a str, version: i64, reason: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PosError::Invalid("shift id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("shift version is required".into()));
            }
            let reason = reason.trim();
            if !(3..=1000).contains(&reason.chars().count()) {
                return Err(PosError::Invalid(
                    "Enter a reason between 3 and 1000 characters.".into(),
                ));
            }
            let body = serde_json::json!({
                "id": id,
                "expectedVersion": version,
                "reason": reason
            });
            let version_text = version.to_string();
            let key = command_key("pos.shift.review", &[id, &version_text, reason]);
            let reply = self.post_cmd("shift.review", &body, &key)?;
            sale_receipt(&reply.body, id, version)?;
            Ok(())
        })
    }

    fn create_cash_movement<'a>(
        &'a self,
        shift: &'a str,
        version: i64,
        amount_minor: i64,
        reason: &'a str,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            if shift.is_empty() {
                return Err(PosError::Invalid("shift id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("shift version is required".into()));
            }
            if amount_minor == 0 || !(-99_999_999_999..=99_999_999_999).contains(&amount_minor) {
                return Err(PosError::Invalid("Review the cash amount.".into()));
            }
            let reason = reason.trim();
            if !(3..=1000).contains(&reason.chars().count()) {
                return Err(PosError::Invalid(
                    "Enter a reason between 3 and 1000 characters.".into(),
                ));
            }
            let body = serde_json::json!({
                "id": shift,
                "expectedVersion": version,
                "amountMinor": amount_minor,
                "reason": reason
            });
            let version_text = version.to_string();
            let amount_text = amount_minor.to_string();
            let key = command_key(
                "pos.cash.create",
                &[shift, &version_text, &amount_text, reason],
            );
            let reply = self.post_cash(&body, &key)?;
            open_receipt(&reply.body)
        })
    }

    fn approve_cash_movement<'a>(
        &'a self,
        shift: &'a str,
        version: i64,
        movement: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if shift.is_empty() {
                return Err(PosError::Invalid("shift id is required".into()));
            }
            if movement.is_empty() {
                return Err(PosError::Invalid("cash movement id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("shift version is required".into()));
            }
            let body = serde_json::json!({
                "id": shift,
                "expectedVersion": version,
                "movementId": movement
            });
            let version_text = version.to_string();
            let key = command_key("pos.cash.approve", &[shift, &version_text, movement]);
            let reply = self.post_cmd("cash.approve", &body, &key)?;
            sale_receipt(&reply.body, shift, version)?;
            Ok(())
        })
    }
}

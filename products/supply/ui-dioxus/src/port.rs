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
pub struct BillAccount {
    pub id: String,
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillDetail {
    pub bill: Bill,
    pub version: i64,
    pub can_review: bool,
    pub can_prepare: bool,
    pub accounts: Vec<BillAccount>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillDecisionInput {
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub variance_account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillDecisionReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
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
pub struct Availability {
    pub warehouse_id: String,
    pub product_id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub warehouse_name: String,
    pub quantity_milli: i64,
    pub reserved_milli: i64,
    pub quarantined_milli: i64,
    pub in_transit_milli: i64,
    pub value_minor: i64,
    pub version: i64,
    pub available_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailabilityPage {
    pub items: Vec<Availability>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Movement {
    pub id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub sku: String,
    pub warehouse_name: String,
    pub quantity_milli: i64,
    pub value_minor: i64,
    pub movement_date: String,
    pub source_type: String,
    pub source_id: String,
    pub order_number: String,
    pub fulfillment_date: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovementPage {
    pub items: Vec<Movement>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqCreateLine {
    pub product_id: String,
    pub quantity: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqCreateInput {
    pub title: String,
    pub warehouse_id: String,
    pub needed_date: String,
    pub demand_evidence: String,
    pub lines: Vec<RfqCreateLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqReceipt {
    pub id: String,
    pub version: i64,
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
    fn list_availability<'a>(&'a self) -> Fut<'a, AvailabilityPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock availability is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_movements<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, MovementPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock movements are not supported by this port".to_owned(),
            ))
        })
    }
    fn create_rfq<'a>(&'a self, _input: &'a RfqCreateInput, _key: &'a str) -> Fut<'a, RfqReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "creating quotation requests is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_bill_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BillDetail>> {
        Box::pin(async move {
            let bill = self.get_bill(id).await?;
            Ok(bill.map(|bill| BillDetail {
                bill,
                version: 0,
                can_review: false,
                can_prepare: false,
                accounts: Vec::new(),
            }))
        })
    }
    fn decide_bill<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a BillDecisionInput,
        _key: &'a str,
    ) -> Fut<'a, BillDecisionReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "deciding supplier bills is not supported by this port".to_owned(),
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

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, SupplyError> {
        if self.slug.is_empty() {
            return Err(SupplyError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(|message| FetchError::Transport(message).into_error())?;
        if !(200..300).contains(&reply.status) {
            return Err(FetchError::Http {
                status: reply.status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {}", reply.status)),
            }
            .into_error());
        }
        data_of(&reply.body)?;
        Ok(reply)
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
                400 | 409 | 422 => SupplyError::Invalid(message),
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

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn bounded_at_least_zero(value: i64) -> bool {
    (0..=MAX_SAFE).contains(&value)
}

fn bounded_signed(value: i64) -> bool {
    (-MAX_SAFE..=MAX_SAFE).contains(&value)
}

fn avail_of(row: &Value) -> Option<Availability> {
    let warehouse_id = req_text(row, "warehouseId")?;
    let product_id = req_text(row, "productId")?;
    if warehouse_id.is_empty() || product_id.is_empty() {
        return None;
    }
    let item = Availability {
        warehouse_id,
        product_id,
        sku: req_text(row, "sku")?,
        name: req_text(row, "name")?,
        unit: req_text(row, "unit")?,
        tracking_mode: req_text(row, "trackingMode")?,
        warehouse_name: req_text(row, "warehouseName")?,
        quantity_milli: req_minor(row, "quantityMilli")?,
        reserved_milli: req_minor(row, "reservedMilli")?,
        quarantined_milli: req_minor(row, "quarantinedMilli")?,
        in_transit_milli: req_minor(row, "inTransitMilli")?,
        value_minor: req_minor(row, "valueMinor")?,
        version: req_minor(row, "version")?,
        available_milli: req_minor(row, "availableMilli")?,
    };
    if !bounded_at_least_zero(item.quantity_milli)
        || !bounded_at_least_zero(item.reserved_milli)
        || !bounded_at_least_zero(item.quarantined_milli)
        || !bounded_at_least_zero(item.in_transit_milli)
        || !bounded_at_least_zero(item.value_minor)
        || !bounded_at_least_zero(item.available_milli)
        || !(1..=MAX_SAFE).contains(&item.version)
    {
        return None;
    }
    Some(item)
}

fn movement_of(row: &Value) -> Option<Movement> {
    let id = req_text(row, "id")?;
    let warehouse_id = req_text(row, "warehouseId")?;
    let product_id = req_text(row, "productId")?;
    let source_type = req_text(row, "sourceType")?;
    if id.is_empty() || warehouse_id.is_empty() || product_id.is_empty() || source_type.is_empty() {
        return None;
    }
    let item = Movement {
        id,
        warehouse_id,
        product_id,
        sku: req_text(row, "sku")?,
        warehouse_name: req_text(row, "warehouseName")?,
        quantity_milli: req_minor(row, "quantityMilli")?,
        value_minor: req_minor(row, "valueMinor")?,
        movement_date: req_text(row, "movementDate")?,
        source_type,
        source_id: req_text(row, "sourceId")?,
        order_number: req_text(row, "orderNumber")?,
        fulfillment_date: req_text(row, "fulfillmentDate")?,
        created_at: req_minor(row, "createdAt")?,
    };
    if !bounded_signed(item.quantity_milli)
        || !bounded_signed(item.value_minor)
        || !bounded_at_least_zero(item.created_at)
    {
        return None;
    }
    Some(item)
}

fn text_ok(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if (3..=2000).contains(&trimmed.len()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let year = u32::from(bytes[0] - b'0') * 1000
        + u32::from(bytes[1] - b'0') * 100
        + u32::from(bytes[2] - b'0') * 10
        + u32::from(bytes[3] - b'0');
    let month = (bytes[5] - b'0') * 10 + (bytes[6] - b'0');
    let day = (bytes[8] - b'0') * 10 + (bytes[9] - b'0');
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn valid_quantity_shape(value: &str) -> bool {
    let (head, tail) = match value.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    !head.is_empty()
        && head.len() <= 12
        && head.bytes().all(|byte| byte.is_ascii_digit())
        && tail.is_none_or(|fraction| {
            !fraction.is_empty()
                && fraction.len() <= 3
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn create_body(input: &RfqCreateInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if key.is_empty() || key.len() > 200 {
        return Err(invalid("Idempotency key is required."));
    }
    let title =
        text_ok(&input.title).ok_or_else(|| invalid("Title needs at least 3 characters."))?;
    let demand_evidence = text_ok(&input.demand_evidence)
        .ok_or_else(|| invalid("Demand evidence needs at least 3 characters."))?;
    if input.warehouse_id.is_empty() || input.warehouse_id.len() > 200 {
        return Err(invalid("Choose a warehouse."));
    }
    if !valid_date(&input.needed_date) {
        return Err(invalid("Choose a valid needed date."));
    }
    if !(1..=20).contains(&input.lines.len()) {
        return Err(invalid("Add between 1 and 20 product lines."));
    }
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if line.product_id.is_empty() || line.product_id.len() > 200 {
            return Err(invalid("Each line needs a product."));
        }
        if !valid_quantity_shape(&line.quantity) {
            return Err(invalid(
                "Quantity must be a number with up to 3 decimal places.",
            ));
        }
        lines.push(serde_json::json!({
            "productId": line.product_id,
            "quantity": line.quantity,
        }));
    }
    Ok(serde_json::json!({
        "title": title,
        "warehouseId": input.warehouse_id,
        "neededDate": input.needed_date,
        "demandEvidence": demand_evidence,
        "lines": lines,
    })
    .to_string())
}

fn receipt_of(data: &Value) -> Result<RfqReceipt, SupplyError> {
    let id = req_text(data, "id").filter(|value| !value.is_empty() && value.len() <= 200);
    let version = req_minor(data, "version").filter(|value| (1..=MAX_SAFE).contains(value));
    match (id, version) {
        (Some(id), Some(version)) => Ok(RfqReceipt { id, version }),
        _ => Err(SupplyError::Unavailable(
            "malformed quotation request receipt".into(),
        )),
    }
}

fn account_of(row: &Value) -> Option<BillAccount> {
    let id = req_text(row, "id")?;
    if id.is_empty() || id.len() > 200 {
        return None;
    }
    Some(BillAccount {
        id,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
    })
}

fn valid_match_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_key(value: &str) -> bool {
    (8..=180).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

fn decide_body(input: &BillDecisionInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if input.action != "approve" && input.action != "return" {
        return Err(invalid("Choose approve or return."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the bill before deciding."));
    }
    let reason =
        text_ok(&input.reason).ok_or_else(|| invalid("Reason needs at least 3 characters."))?;
    let mut body = serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": reason,
    });
    if let Some(account) = &input.variance_account_id {
        if account.is_empty() || account.len() > 200 {
            return Err(invalid("Choose a valid variance account."));
        }
        body["varianceAccountId"] = Value::String(account.clone());
    }
    Ok(body.to_string())
}

fn decide_receipt_of(
    data: &Value,
    id: &str,
    input: &BillDecisionInput,
) -> Result<BillDecisionReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier bill decision receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let want_status = if input.action == "approve" {
        "approved"
    } else {
        "returned"
    };
    let want_version = input.expected_version.checked_add(1).ok_or_else(bad)?;
    if rid != id || version != want_version || status != want_status {
        return Err(bad());
    }
    Ok(BillDecisionReceipt {
        id: rid,
        version,
        status,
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

    fn get_bill_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BillDetail>> {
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
            let can_review = match data.get("canReview") {
                Some(Value::Bool(value)) => *value,
                _ => {
                    return Err(SupplyError::Unavailable("missing canReview".into()));
                }
            };
            let can_prepare = match data.get("canPrepare") {
                Some(Value::Bool(value)) => *value,
                _ => {
                    return Err(SupplyError::Unavailable("missing canPrepare".into()));
                }
            };
            let bill = bill_of(raw)
                .ok_or_else(|| SupplyError::Unavailable("malformed bill row".into()))?;
            if bill.id != id {
                return Err(SupplyError::Unavailable("bill id mismatch".into()));
            }
            let version = req_minor(raw, "version")
                .filter(|value| (1..=MAX_SAFE).contains(value))
                .ok_or_else(|| SupplyError::Unavailable("missing bill version".into()))?;
            let rows = data
                .get("accounts")
                .and_then(Value::as_array)
                .ok_or_else(|| SupplyError::Unavailable("missing accounts".into()))?;
            let accounts = rows
                .iter()
                .map(|row| {
                    account_of(row)
                        .ok_or_else(|| SupplyError::Unavailable("malformed account row".into()))
                })
                .collect::<Result<Vec<BillAccount>, SupplyError>>()?;
            Ok(Some(BillDetail {
                bill,
                version,
                can_review,
                can_prepare,
                accounts,
            }))
        })
    }

    fn decide_bill<'a>(
        &'a self,
        id: &'a str,
        input: &'a BillDecisionInput,
        key: &'a str,
    ) -> Fut<'a, BillDecisionReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_match_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the bill before deciding.".to_owned(),
                ));
            }
            let body = decide_body(&input, &key)?;
            let suffix = format!("/supplier-bills/{}", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            decide_receipt_of(&data, &id, &input)
        })
    }

    fn list_availability<'a>(&'a self) -> Fut<'a, AvailabilityPage> {
        Box::pin(async move {
            let reply = self.get("/inventory/availability")?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| SupplyError::Unavailable(error.to_string()))?;
            let currency = root
                .get("currency")
                .and_then(Value::as_str)
                .ok_or_else(|| SupplyError::Unavailable("missing currency".into()))?
                .to_owned();
            let rows = data_of(&reply.body)?.as_array().cloned().ok_or_else(|| {
                SupplyError::Unavailable("missing availability in Supply response".into())
            })?;
            let items = rows
                .iter()
                .map(|row| {
                    avail_of(row).ok_or_else(|| {
                        SupplyError::Unavailable("malformed availability row".into())
                    })
                })
                .collect::<Result<Vec<Availability>, SupplyError>>()?;
            Ok(AvailabilityPage { items, currency })
        })
    }

    fn list_movements<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, MovementPage> {
        let cursor = cursor.map(str::to_owned);
        Box::pin(async move {
            if let Some(value) = cursor.as_deref() {
                if value.is_empty() || value.len() > 400 || value.chars().any(char::is_control) {
                    return Err(SupplyError::Invalid(
                        "Use the cursor from the current movement page.".to_owned(),
                    ));
                }
            }
            let suffix = match cursor.as_deref() {
                Some(value) => format!("/inventory/movements?cursor={}", escape(value)),
                None => "/inventory/movements".to_owned(),
            };
            let reply = self.get(&suffix)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| SupplyError::Unavailable(error.to_string()))?;
            let next_cursor = match root.get("nextCursor") {
                Some(Value::Null) => None,
                Some(Value::String(value)) => Some(value.clone()),
                _ => {
                    return Err(SupplyError::Unavailable("missing nextCursor".into()));
                }
            };
            let rows = data_of(&reply.body)?.as_array().cloned().ok_or_else(|| {
                SupplyError::Unavailable("missing movements in Supply response".into())
            })?;
            let items = rows
                .iter()
                .map(|row| {
                    movement_of(row)
                        .ok_or_else(|| SupplyError::Unavailable("malformed movement row".into()))
                })
                .collect::<Result<Vec<Movement>, SupplyError>>()?;
            Ok(MovementPage { items, next_cursor })
        })
    }

    fn create_rfq<'a>(&'a self, input: &'a RfqCreateInput, key: &'a str) -> Fut<'a, RfqReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = create_body(&input, &key)?;
            let reply = self.post("/procurement-rfqs", &body, &key)?;
            let data = data_of(&reply.body)?;
            receipt_of(&data)
        })
    }
}

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Submit,
    Approve,
    Return,
    Cancel,
    Convert,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Submit => "submit",
            Action::Approve => "approve",
            Action::Return => "return",
            Action::Cancel => "cancel",
            Action::Convert => "convert",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub sku: String,
    pub description: String,
    pub quantity_milli: i64,
    pub fulfilled_milli: i64,
    pub price_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub ordinal: i64,
    pub item_type: String,
    pub unit: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    pub doc: Doc,
    pub party_id: String,
    pub version: i64,
    pub order_date: String,
    pub due_date: String,
    pub note: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub discount_approval_required: bool,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub id: String,
    pub state: String,
    pub version: i64,
    pub sales_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReserveAction {
    Reserve,
    Release,
}

impl ReserveAction {
    pub fn as_str(self) -> &'static str {
        match self {
            ReserveAction::Reserve => "reserve",
            ReserveAction::Release => "release",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReserveReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FulfillReceipt {
    pub id: String,
    pub fulfillment_id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoiceReceipt {
    pub id: String,
    pub invoice_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SalesError {
    Unauthorized,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for SalesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SalesError::Unauthorized => write!(f, "unauthorized"),
            SalesError::NotFound => write!(f, "not found"),
            SalesError::Conflict(message) => write!(f, "conflict: {message}"),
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
    fn get_quote_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Detail>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "order detail is not available from this source".into(),
            ))
        })
    }
    fn get_order_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Detail>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "order detail is not available from this source".into(),
            ))
        })
    }
    fn transition<'a>(
        &'a self,
        _id: &'a str,
        _action: Action,
        _expected_version: i64,
        _reason: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, Receipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "order status workflow is not available from this source".into(),
            ))
        })
    }
    fn change_reservation<'a>(
        &'a self,
        _id: &'a str,
        _action: ReserveAction,
        _expected_version: i64,
        _line_id: &'a str,
        _quantity_milli: i64,
        _expires_at: Option<i64>,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ReserveReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "stock reservation is not available from this source".into(),
            ))
        })
    }
    fn complete_service<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _date: &'a str,
        _evidence_note: &'a str,
        _lines: &'a [(String, i64)],
        _key: &'a str,
    ) -> Fut<'a, FulfillReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "service completion is not available from this source".into(),
            ))
        })
    }
    fn invoice_fulfillment<'a>(
        &'a self,
        _fulfillment_id: &'a str,
        _expected_version: i64,
        _date: &'a str,
        _due_date: &'a str,
        _key: &'a str,
    ) -> Fut<'a, InvoiceReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "fulfillment invoicing is not available from this source".into(),
            ))
        })
    }
    fn list_quotes_filtered<'a>(
        &'a self,
        _cursor: Option<&'a str>,
        _search: &'a str,
        _status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "filtered quotation list is not available from this source".into(),
            ))
        })
    }
    fn list_orders_filtered<'a>(
        &'a self,
        _cursor: Option<&'a str>,
        _search: &'a str,
        _status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "filtered sales order list is not available from this source".into(),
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
        if !seg_ok(&self.slug) {
            return Err(FetchError::Invalid("holding slug is invalid".into()));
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

    fn post(
        &self,
        suffix: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, SalesError> {
        if self.slug.is_empty() {
            return Err(SalesError::Invalid("holding slug is required".into()));
        }
        if !seg_ok(&self.slug) {
            return Err(SalesError::Invalid("holding slug is invalid".into()));
        }
        let mut headers = self.send_headers();
        headers.extend(extra.iter().cloned());
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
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
                409 => SalesError::Conflict(message),
                400 | 422 => SalesError::Invalid(message),
                _ => SalesError::Unavailable(message),
            },
        }
    }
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

fn opt_text(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        None | Some(Value::Null) => Some(String::new()),
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => None,
    }
}

fn line_of(row: &Value) -> Option<Line> {
    let quantity = num_req(row, "quantity_milli")?;
    let fulfilled = num_req(row, "fulfilled_milli")?;
    let price = num_req(row, "price_minor")?;
    let subtotal = num_req(row, "subtotal_minor")?;
    let tax = num_req(row, "tax_minor")?;
    let ordinal = num_req(row, "ordinal")?;
    let tax_bps = num_req(row, "tax_bps")?;
    if quantity <= 0
        || fulfilled < 0
        || fulfilled > quantity
        || price < 0
        || subtotal < 0
        || tax < 0
        || ordinal < 0
        || !(0..=10_000).contains(&tax_bps)
    {
        return None;
    }
    let item_type = text_req(row, &["item_type"])?;
    if item_type != "stock" && item_type != "service" {
        return None;
    }
    text_req(row, &["product_id"])?;
    Some(Line {
        id: text_req(row, &["id"])?,
        sku: row.get("sku").and_then(Value::as_str)?.to_owned(),
        description: row.get("description").and_then(Value::as_str)?.to_owned(),
        quantity_milli: quantity,
        fulfilled_milli: fulfilled,
        price_minor: price,
        subtotal_minor: subtotal,
        tax_minor: tax,
        ordinal,
        item_type,
        unit: row.get("unit").and_then(Value::as_str)?.to_owned(),
    })
}

fn detail_of(data: &Value, kind: &str, id: &str) -> Result<Option<Detail>, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales document detail".into());
    let row = data
        .get("order")
        .filter(|value| value.is_object())
        .ok_or_else(bad)?;
    let rows = data
        .get("lines")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(bad)?;
    let found = text_req(row, &["kind"]).ok_or_else(bad)?;
    if found != kind {
        return Ok(None);
    }
    let doc = doc_of(row, kind).ok_or_else(bad)?;
    if doc.id != id {
        return Err(SalesError::Unavailable("sales document id mismatch".into()));
    }
    let version = num_req(row, "version")
        .filter(|value| *value >= 1)
        .ok_or_else(bad)?;
    let party_id = text_req(row, &["party_id"]).ok_or_else(bad)?;
    let mut lines = Vec::with_capacity(rows.len());
    for item in rows {
        lines.push(line_of(item).ok_or_else(bad)?);
    }
    lines.sort_by_key(|line| line.ordinal);
    let mut seen: Vec<&str> = Vec::with_capacity(lines.len());
    let mut subtotal: i64 = 0;
    let mut tax: i64 = 0;
    for line in &lines {
        if seen.contains(&line.id.as_str()) {
            return Err(bad());
        }
        seen.push(&line.id);
        subtotal = subtotal.checked_add(line.subtotal_minor).ok_or_else(bad)?;
        tax = tax.checked_add(line.tax_minor).ok_or_else(bad)?;
    }
    let order_subtotal = num_req(row, "subtotal_minor").ok_or_else(bad)?;
    let order_tax = num_req(row, "tax_minor").ok_or_else(bad)?;
    if subtotal != order_subtotal || tax != order_tax {
        return Err(bad());
    }
    Ok(Some(Detail {
        doc,
        party_id,
        version,
        order_date: opt_text(row, "order_date").ok_or_else(bad)?,
        due_date: opt_text(row, "due_date").ok_or_else(bad)?,
        note: opt_text(row, "note").ok_or_else(bad)?,
        subtotal_minor: order_subtotal,
        tax_minor: order_tax,
        discount_approval_required: row
            .get("discount_approval_required")
            .and_then(Value::as_i64)
            == Some(1),
        lines,
    }))
}

fn receipt_of(data: &Value, id: &str) -> Result<Receipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed transition receipt".into());
    let row = data.as_object().ok_or_else(bad)?;
    if row.len() != 4 {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id {
        return Err(SalesError::Unavailable(
            "transition receipt id mismatch".into(),
        ));
    }
    let state = text_req(data, &["state"]).ok_or_else(bad)?;
    if !matches!(
        state.as_str(),
        "draft"
            | "submitted"
            | "confirmed"
            | "partially_fulfilled"
            | "fulfilled"
            | "converted"
            | "cancelled"
    ) {
        return Err(bad());
    }
    let version = num_req(data, "version")
        .filter(|value| *value >= 1)
        .ok_or_else(bad)?;
    let sales_id = match data.get("salesId") {
        Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => return Err(bad()),
    };
    if (state == "converted") != sales_id.is_some() {
        return Err(bad());
    }
    Ok(Receipt {
        id: rid,
        state,
        version,
        sales_id,
    })
}

pub(crate) fn valid_date(value: &str) -> bool {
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
    let year = value[0..4].parse::<i32>().ok();
    let month = value[5..7].parse::<u32>().ok();
    let day = value[8..10].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day)) = (year, month, day) else {
        return false;
    };
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    day <= days
}

fn seg_ok(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value
            .bytes()
            .any(|byte| byte <= b' ' || byte == 0x7f || byte == b'/' || byte == b'\\')
}

fn qty_milli_text(milli: i64) -> String {
    let whole = milli / 1000;
    let frac = milli % 1000;
    if frac == 0 {
        format!("{whole}")
    } else {
        let text = format!("{frac:03}").trim_end_matches('0').to_owned();
        format!("{whole}.{text}")
    }
}

fn reserve_receipt_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<ReserveReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed reservation receipt".into());
    let row = data.as_object().ok_or_else(bad)?;
    if row.len() != 2 {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id || rid.len() > 200 {
        return Err(SalesError::Unavailable(
            "reservation receipt id mismatch".into(),
        ));
    }
    let version = num_req(data, "version").ok_or_else(bad)?;
    let want = expected_version.checked_add(1).ok_or_else(bad)?;
    if version != want {
        return Err(SalesError::Unavailable(
            "reservation receipt version mismatch".into(),
        ));
    }
    Ok(ReserveReceipt { id: rid, version })
}

fn fulfill_receipt_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<FulfillReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed fulfillment receipt".into());
    let row = data.as_object().ok_or_else(bad)?;
    if row.len() != 4 {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id || rid.len() > 200 {
        return Err(SalesError::Unavailable(
            "fulfillment receipt id mismatch".into(),
        ));
    }
    let fulfillment_id = text_req(data, &["fulfillmentId"]).ok_or_else(bad)?;
    if fulfillment_id.len() > 200 {
        return Err(bad());
    }
    let state = text_req(data, &["state"]).ok_or_else(bad)?;
    if !matches!(state.as_str(), "partially_fulfilled" | "fulfilled") {
        return Err(bad());
    }
    let version = num_req(data, "version").ok_or_else(bad)?;
    let want = expected_version.checked_add(1).ok_or_else(bad)?;
    if version != want {
        return Err(SalesError::Unavailable(
            "fulfillment receipt version mismatch".into(),
        ));
    }
    Ok(FulfillReceipt {
        id: rid,
        fulfillment_id,
        version,
        state,
    })
}

fn invoice_receipt_of(data: &Value, key: &str) -> Result<InvoiceReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed invoice receipt".into());
    let row = data.as_object().ok_or_else(bad)?;
    if row.len() != 2 {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid.len() > 200 {
        return Err(bad());
    }
    let invoice_id = text_req(data, &["invoiceId"]).ok_or_else(bad)?;
    if invoice_id != format!("invoice-{key}") {
        return Err(SalesError::Unavailable(
            "invoice receipt id mismatch".into(),
        ));
    }
    Ok(InvoiceReceipt {
        id: rid,
        invoice_id,
    })
}

fn data_of(body: &str) -> Result<Value, SalesError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| SalesError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| SalesError::Unavailable("missing data envelope".into()))
}

fn kind_suffix(kind: &str, cursor: Option<&str>) -> Result<String, SalesError> {
    if !matches!(kind, "quote" | "sales") {
        return Err(SalesError::Invalid("invalid sales document kind".into()));
    }
    let mut suffix = format!("/sales/documents?kind={}", escape(kind));
    if let Some(cursor) = cursor.filter(|value| !value.is_empty()) {
        suffix.push_str(&format!("&cursor={}", escape(cursor)));
    }
    Ok(suffix)
}

fn filtered_suffix(
    kind: &str,
    cursor: Option<&str>,
    search: &str,
    status: Option<&str>,
) -> Result<String, SalesError> {
    if !matches!(kind, "quote" | "sales") {
        return Err(SalesError::Invalid("invalid sales document kind".into()));
    }
    let search = search.trim();
    if search.chars().count() > 200 || search.chars().any(char::is_control) {
        return Err(SalesError::Invalid(
            "Search must be 200 characters or fewer without control characters.".into(),
        ));
    }
    let status = status.map(str::trim).filter(|value| !value.is_empty());
    if let Some(value) = status {
        if !matches!(
            value,
            "draft"
                | "submitted"
                | "confirmed"
                | "partially_fulfilled"
                | "fulfilled"
                | "converted"
                | "cancelled"
        ) {
            return Err(SalesError::Invalid(
                "Choose an available sales document status.".into(),
            ));
        }
    }
    if let Some(value) = cursor {
        if value.len() > 4_096 {
            return Err(SalesError::Invalid(
                "Restart this sales document search to load results.".into(),
            ));
        }
    }
    let mut suffix = format!("/sales/documents?kind={}", escape(kind));
    if !search.is_empty() {
        suffix.push_str(&format!("&q={}", escape(search)));
    }
    if let Some(value) = status {
        suffix.push_str(&format!("&status={}", escape(value)));
    }
    if let Some(value) = cursor.filter(|value| !value.is_empty()) {
        suffix.push_str(&format!("&cursor={}", escape(value)));
    }
    Ok(suffix)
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
            let reply = self.get(&kind_suffix("quote", cursor)?)?;
            page_of(&data_of(&reply.body)?, "quote")
        })
    }

    fn get_quote<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move { self.get_doc(id, "quote", "quote id is required").await })
    }

    fn list_orders<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get(&kind_suffix("sales", cursor)?)?;
            page_of(&data_of(&reply.body)?, "sales")
        })
    }

    fn list_quotes_filtered<'a>(
        &'a self,
        cursor: Option<&'a str>,
        search: &'a str,
        status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get(&filtered_suffix("quote", cursor, search, status)?)?;
            page_of(&data_of(&reply.body)?, "quote")
        })
    }

    fn list_orders_filtered<'a>(
        &'a self,
        cursor: Option<&'a str>,
        search: &'a str,
        status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get(&filtered_suffix("sales", cursor, search, status)?)?;
            page_of(&data_of(&reply.body)?, "sales")
        })
    }

    fn get_order<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move {
            self.get_doc(id, "sales", "sales order id is required")
                .await
        })
    }

    fn get_quote_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Detail>> {
        Box::pin(async move { self.get_detail(id, "quote", "quote id is required").await })
    }

    fn get_order_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Detail>> {
        Box::pin(async move {
            self.get_detail(id, "sales", "sales order id is required")
                .await
        })
    }

    fn transition<'a>(
        &'a self,
        id: &'a str,
        action: Action,
        expected_version: i64,
        reason: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, Receipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("sales order id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid sales order id".into()));
            }
            if expected_version < 1 {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let reason = reason.map(str::trim).filter(|value| !value.is_empty());
            if let Some(value) = reason {
                if value.chars().count() > 1000 {
                    return Err(SalesError::Invalid("reason is too long".into()));
                }
            }
            let body = match reason {
                Some(value) => serde_json::json!({
                    "action": action.as_str(),
                    "expectedVersion": expected_version,
                    "reason": value,
                }),
                None => serde_json::json!({
                    "action": action.as_str(),
                    "expectedVersion": expected_version,
                }),
            };
            let suffix = format!("/commerce/orders/{}/transition", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            receipt_of(&data_of(&reply.body)?, id)
        })
    }

    fn change_reservation<'a>(
        &'a self,
        id: &'a str,
        action: ReserveAction,
        expected_version: i64,
        line_id: &'a str,
        quantity_milli: i64,
        expires_at: Option<i64>,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ReserveReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("sales order id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid sales order id".into()));
            }
            if expected_version < 1 {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if line_id.is_empty() {
                return Err(SalesError::Invalid("order line is required".into()));
            }
            if quantity_milli <= 0 {
                return Err(SalesError::Invalid("quantity is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let reason = reason.trim();
            if !(3..=500).contains(&reason.len()) {
                return Err(SalesError::Invalid(
                    "Add a reservation reason of 3 to 500 characters.".into(),
                ));
            }
            let expiry = match action {
                ReserveAction::Reserve => {
                    let value = expires_at.filter(|held| *held >= 1).ok_or_else(|| {
                        SalesError::Invalid("reservation expiry is required".into())
                    })?;
                    Some(value)
                }
                ReserveAction::Release => None,
            };
            let quantity = qty_milli_text(quantity_milli);
            let body = match expiry {
                Some(value) => serde_json::json!({
                    "expectedVersion": expected_version,
                    "action": action.as_str(),
                    "lineId": line_id,
                    "quantity": quantity,
                    "expiresAt": value,
                    "reason": reason,
                }),
                None => serde_json::json!({
                    "expectedVersion": expected_version,
                    "action": action.as_str(),
                    "lineId": line_id,
                    "quantity": quantity,
                    "reason": reason,
                }),
            };
            let suffix = format!("/commerce/orders/{}/reservations", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            reserve_receipt_of(&data_of(&reply.body)?, id, expected_version)
        })
    }

    fn complete_service<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        date: &'a str,
        evidence_note: &'a str,
        lines: &'a [(String, i64)],
        key: &'a str,
    ) -> Fut<'a, FulfillReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("sales order id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid sales order id".into()));
            }
            if !(1..=9_007_199_254_740_991).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let date = date.trim();
            if !valid_date(date) {
                return Err(SalesError::Invalid(
                    "Use a completion date (YYYY-MM-DD).".into(),
                ));
            }
            let note = evidence_note.trim();
            if !(3..=1000).contains(&note.chars().count()) {
                return Err(SalesError::Invalid(
                    "Describe the service completed and who confirmed it (3 to 1,000 characters)."
                        .into(),
                ));
            }
            if lines.is_empty() || lines.len() > 20 {
                return Err(SalesError::Invalid(
                    "complete at least one service line".into(),
                ));
            }
            let mut wire_lines = Vec::with_capacity(lines.len());
            for (line_id, quantity_milli) in lines {
                if line_id.is_empty() || line_id.len() > 200 || *quantity_milli <= 0 {
                    return Err(SalesError::Invalid("invalid service line quantity".into()));
                }
                wire_lines.push(serde_json::json!({
                    "lineId": line_id,
                    "quantity": qty_milli_text(*quantity_milli),
                }));
            }
            let body = serde_json::json!({
                "completionMode": "service",
                "expectedVersion": expected_version,
                "date": date,
                "evidenceNote": note,
                "lines": wire_lines,
            });
            let suffix = format!("/commerce/orders/{}/fulfill", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            fulfill_receipt_of(&data_of(&reply.body)?, id, expected_version)
        })
    }

    fn invoice_fulfillment<'a>(
        &'a self,
        fulfillment_id: &'a str,
        expected_version: i64,
        date: &'a str,
        due_date: &'a str,
        key: &'a str,
    ) -> Fut<'a, InvoiceReceipt> {
        Box::pin(async move {
            if fulfillment_id.is_empty() {
                return Err(SalesError::Invalid("fulfillment id is required".into()));
            }
            if !seg_ok(fulfillment_id) {
                return Err(SalesError::Invalid("invalid fulfillment id".into()));
            }
            if !(1..=9_007_199_254_740_991).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let date = date.trim();
            if !valid_date(date) {
                return Err(SalesError::Invalid(
                    "Use an invoice date (YYYY-MM-DD).".into(),
                ));
            }
            let due_date = due_date.trim();
            if !valid_date(due_date) || due_date < date {
                return Err(SalesError::Invalid(
                    "Use a due date on or after the invoice date.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "date": date,
                "dueDate": due_date,
            });
            let suffix = format!("/commerce/fulfillments/{}/invoice", escape(fulfillment_id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            invoice_receipt_of(&data_of(&reply.body)?, key)
        })
    }
}

impl<T: Transport> HttpSalesPort<T> {
    async fn get_detail(
        &self,
        id: &str,
        kind: &str,
        missing: &str,
    ) -> Result<Option<Detail>, SalesError> {
        if id.is_empty() {
            return Err(SalesError::Invalid(missing.into()));
        }
        if !seg_ok(id) {
            return Err(SalesError::Invalid("invalid sales document id".into()));
        }
        let suffix = format!("/commerce/orders/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["ORDER_NOT_FOUND"])? else {
            return Ok(None);
        };
        detail_of(&data_of(&reply.body)?, kind, id)
    }

    async fn get_doc(
        &self,
        id: &str,
        kind: &str,
        missing: &str,
    ) -> Result<Option<Doc>, SalesError> {
        if id.is_empty() {
            return Err(SalesError::Invalid(missing.into()));
        }
        if !seg_ok(id) {
            return Err(SalesError::Invalid("invalid sales document id".into()));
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

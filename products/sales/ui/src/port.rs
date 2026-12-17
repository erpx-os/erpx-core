use std::collections::BTreeSet;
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
pub struct PriceList {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub currency: String,
    pub customer_id: Option<String>,
    pub customer_name: Option<String>,
    pub valid_from: String,
    pub valid_until: String,
    pub max_bps: i64,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub approval_reason: Option<String>,
    pub activated_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceItem {
    pub id: String,
    pub price_list_id: String,
    pub product_id: String,
    pub sku: String,
    pub product_name: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub ordinal: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceWorkspace {
    pub lists: Vec<PriceList>,
    pub items: Vec<PriceItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceItemIn {
    pub product_id: String,
    pub price_minor: i64,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceInput {
    pub name: String,
    pub currency: String,
    pub customer_id: Option<String>,
    pub valid_from: String,
    pub valid_until: String,
    pub max_bps: i64,
    pub items: Vec<PriceItemIn>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceAct {
    Activate,
    Cancel,
}

impl PriceAct {
    pub fn as_str(self) -> &'static str {
        match self {
            PriceAct::Activate => "activate",
            PriceAct::Cancel => "cancel",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvcProduct {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvcView {
    pub company_id: String,
    pub available: bool,
    pub context_key: Option<String>,
    pub currency: Option<String>,
    pub can_create: bool,
    pub products: Vec<SvcProduct>,
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvcInput {
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub price_minor: i64,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvcReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FuAct {
    Reassign,
    Complete,
    Cancel,
}

impl FuAct {
    pub fn as_str(self) -> &'static str {
        match self {
            FuAct::Reassign => "reassign",
            FuAct::Complete => "complete",
            FuAct::Cancel => "cancel",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            FuAct::Reassign => "open",
            FuAct::Complete => "completed",
            FuAct::Cancel => "cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuRecipient {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuItem {
    pub id: String,
    pub order_id: String,
    pub order_number: String,
    pub customer_name: String,
    pub owner_id: String,
    pub owner_name: String,
    pub owner_eligible: bool,
    pub due_date: String,
    pub next_action: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuSource {
    pub id: String,
    pub kind: String,
    pub number: String,
    pub party_name: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuView {
    pub order: Option<FuSource>,
    pub items: Vec<FuItem>,
    pub recipients: Vec<FuRecipient>,
    pub can_create: bool,
    pub can_manage: bool,
    pub user_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuEvent {
    pub id: String,
    pub version: i64,
    pub action: String,
    pub due_date: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuDetail {
    pub item: FuItem,
    pub history: Vec<FuEvent>,
    pub recipients: Vec<FuRecipient>,
    pub can_complete: bool,
    pub can_manage: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuCreate {
    pub order_id: String,
    pub owner_id: String,
    pub due_date: String,
    pub next_action: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuChange {
    pub action: FuAct,
    pub owner_id: Option<String>,
    pub due_date: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SalesError {
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for SalesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SalesError::Unauthorized => write!(f, "unauthorized"),
            SalesError::Forbidden => write!(f, "forbidden"),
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
    fn pricing_workspace<'a>(&'a self) -> Fut<'a, PriceWorkspace> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "price-list workspace is not available from this source".into(),
            ))
        })
    }
    fn create_price_list<'a>(
        &'a self,
        _input: &'a PriceInput,
        _key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "price-list creation is not available from this source".into(),
            ))
        })
    }
    fn update_price_list<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a PriceInput,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "price-list update is not available from this source".into(),
            ))
        })
    }
    fn decide_price_list<'a>(
        &'a self,
        _id: &'a str,
        _act: PriceAct,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "price-list decision is not available from this source".into(),
            ))
        })
    }
    fn service_view<'a>(&'a self) -> Fut<'a, SvcView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "service catalogue is not available from this source".into(),
            ))
        })
    }
    fn create_service_product<'a>(
        &'a self,
        _input: &'a SvcInput,
        _key: &'a str,
    ) -> Fut<'a, SvcReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "service item creation is not available from this source".into(),
            ))
        })
    }
    fn followup_workspace<'a>(&'a self, _order_id: Option<&'a str>) -> Fut<'a, FuView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "follow-up workspace is not available from this source".into(),
            ))
        })
    }
    fn followup_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<FuDetail>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "follow-up detail is not available from this source".into(),
            ))
        })
    }
    fn create_followup<'a>(
        &'a self,
        _input: &'a FuCreate,
        _key: &'a str,
    ) -> Fut<'a, FuReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "follow-up creation is not available from this source".into(),
            ))
        })
    }
    fn change_followup<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _input: &'a FuChange,
        _key: &'a str,
    ) -> Fut<'a, FuReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "follow-up change is not available from this source".into(),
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
                401 => SalesError::Unauthorized,
                403 => SalesError::Forbidden,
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
        counterparty: text_req(row, &["party_name"])?,
        total_minor: total,
        currency: text_req(row, &["currency"])?,
        state: text_req(row, &["state", "status"])?,
    })
}

fn opt_text(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::Null) => Some(String::new()),
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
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
    let found = text_req(row, &["kind"]).ok_or_else(bad)?;
    if found != kind {
        return Ok(None);
    }
    let rows = data
        .get("lines")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(bad)?;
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
        discount_approval_required: match row
            .get("discount_approval_required")
            .and_then(Value::as_i64)
        {
            Some(0) => false,
            Some(1) => true,
            _ => return Err(bad()),
        },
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

fn note_ok(value: &str, limit: usize) -> bool {
    value.chars().count() <= limit
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

fn id_like(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(|character| character.is_control() || character.is_whitespace())
}

fn exact_keys(row: &Value, keys: &[&str]) -> bool {
    row.as_object().is_some_and(|object| {
        object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key))
    })
}

fn null_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) => Some(Some(text.clone())),
        _ => None,
    }
}

fn plist_of(row: &Value, company: Option<&str>) -> Option<PriceList> {
    if !exact_keys(
        row,
        &[
            "id",
            "company_id",
            "name",
            "currency",
            "customer_id",
            "valid_from",
            "valid_until",
            "max_auto_discount_bps",
            "status",
            "version",
            "created_by",
            "approved_by",
            "approval_reason",
            "activated_at",
            "created_at",
            "updated_at",
            "customer_name",
        ],
    ) {
        return None;
    }
    let company_id = text_req(row, &["company_id"])?;
    if company.is_some_and(|held| held != company_id) {
        return None;
    }
    let name = text_req(row, &["name"])?;
    if !(3..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return None;
    }
    let currency = text_req(row, &["currency"])?;
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return None;
    }
    let valid_from = text_req(row, &["valid_from"])?;
    let valid_until = text_req(row, &["valid_until"])?;
    if !valid_date(&valid_from) || !valid_date(&valid_until) || valid_until < valid_from {
        return None;
    }
    let max_bps = num_req(row, "max_auto_discount_bps")?;
    if !(0..=10_000).contains(&max_bps) {
        return None;
    }
    let status = text_req(row, &["status"])?;
    if !matches!(status.as_str(), "draft" | "active" | "superseded" | "cancelled") {
        return None;
    }
    let version = num_req(row, "version")?;
    if version < 1 {
        return None;
    }
    let id = text_req(row, &["id"])?;
    if !id_like(&id) {
        return None;
    }
    let created_by = text_req(row, &["created_by"])?;
    if !id_like(&created_by) {
        return None;
    }
    let customer_id = null_text(row, "customer_id")?;
    if customer_id.as_deref().is_some_and(|value| !id_like(value)) {
        return None;
    }
    let approved_by = null_text(row, "approved_by")?;
    if approved_by.as_deref().is_some_and(|value| !id_like(value)) {
        return None;
    }
    let approval_reason = null_text(row, "approval_reason")?;
    if approval_reason
        .as_deref()
        .is_some_and(|value| !note_ok(value, 1000))
    {
        return None;
    }
    let activated_at = match row.get("activated_at") {
        Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_i64()?),
        _ => return None,
    };
    if activated_at.is_some_and(|value| value < 0) {
        return None;
    }
    let created_at = num_req(row, "created_at")?;
    let updated_at = num_req(row, "updated_at")?;
    if created_at < 0 || updated_at < created_at {
        return None;
    }
    if status == "active"
        && (approved_by.is_none()
            || approved_by.as_deref() == Some(created_by.as_str())
            || approval_reason.is_none()
            || activated_at.is_none())
    {
        return None;
    }
    let customer_name = null_text(row, "customer_name")?;
    if customer_name.as_deref().is_some_and(|value| value.chars().count() > 2000) {
        return None;
    }
    Some(PriceList {
        id,
        company_id,
        name,
        currency,
        customer_id,
        customer_name,
        valid_from,
        valid_until,
        max_bps,
        status,
        version,
        created_by,
        approved_by,
        approval_reason,
        activated_at,
    })
}

fn pitem_of(row: &Value) -> Option<PriceItem> {
    if !exact_keys(
        row,
        &[
            "id",
            "price_list_id",
            "product_id",
            "price_minor",
            "tax_bps",
            "ordinal",
            "sku",
            "product_name",
        ],
    ) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    let price_list_id = text_req(row, &["price_list_id"])?;
    let product_id = text_req(row, &["product_id"])?;
    if !id_like(&id) || !id_like(&price_list_id) || !id_like(&product_id) {
        return None;
    }
    let price_minor = num_req(row, "price_minor")?;
    let tax_bps = num_req(row, "tax_bps")?;
    let ordinal = num_req(row, "ordinal")?;
    if price_minor < 0 || !(0..=10_000).contains(&tax_bps) || ordinal < 0 {
        return None;
    }
    let sku = row.get("sku").and_then(Value::as_str)?.to_owned();
    let product_name = row.get("product_name").and_then(Value::as_str)?.to_owned();
    if sku.chars().count() > 200 || product_name.chars().count() > 1024 {
        return None;
    }
    Some(PriceItem {
        id,
        price_list_id,
        product_id,
        sku,
        product_name,
        price_minor,
        tax_bps,
        ordinal,
    })
}

fn workspace_of(root: &Value, company: Option<&str>) -> Result<PriceWorkspace, SalesError> {
    let bad = || SalesError::Unavailable("malformed price-list workspace".into());
    let object = root.as_object().ok_or_else(bad)?;
    let data = if object.contains_key("lists") {
        if object.len() != 2 || !object.contains_key("items") {
            return Err(bad());
        }
        root.clone()
    } else {
        let held = root.get("data").filter(|value| value.is_object()).ok_or_else(bad)?;
        if !exact_keys(held, &["lists", "items"]) {
            return Err(bad());
        }
        held.clone()
    };
    let list_rows = data
        .get("lists")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 500)
        .ok_or_else(bad)?;
    let item_rows = data
        .get("items")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 5000)
        .ok_or_else(bad)?;
    let mut lists = Vec::with_capacity(list_rows.len());
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for row in list_rows {
        let list = plist_of(row, company).ok_or_else(bad)?;
        if !ids.insert(list.id.clone()) {
            return Err(bad());
        }
        lists.push(list);
    }
    let mut items = Vec::with_capacity(item_rows.len());
    let mut products: BTreeSet<(String, String)> = BTreeSet::new();
    let mut ordinals: BTreeSet<(String, i64)> = BTreeSet::new();
    for row in item_rows {
        let item = pitem_of(row).ok_or_else(bad)?;
        if !ids.contains(&item.price_list_id)
            || !products.insert((item.price_list_id.clone(), item.product_id.clone()))
            || !ordinals.insert((item.price_list_id.clone(), item.ordinal))
        {
            return Err(bad());
        }
        items.push(item);
    }
    Ok(PriceWorkspace { lists, items })
}

fn price_receipt_of(
    data: &Value,
    id: &str,
    status: &str,
    version: i64,
) -> Result<PriceReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed price-list receipt".into());
    if !exact_keys(data, &["id", "status", "version"]) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id {
        return Err(SalesError::Unavailable(
            "price-list receipt id mismatch".into(),
        ));
    }
    let found = text_req(data, &["status"]).ok_or_else(bad)?;
    if found != status {
        return Err(bad());
    }
    let held = num_req(data, "version").ok_or_else(bad)?;
    if held != version {
        return Err(SalesError::Unavailable(
            "price-list receipt version mismatch".into(),
        ));
    }
    Ok(PriceReceipt {
        id: rid,
        status: found,
        version: held,
    })
}

fn svc_text(row: &Value, key: &str, limit: usize) -> Option<String> {
    let text = text_req(row, &[key])?;
    if text.chars().count() > limit || text.chars().any(char::is_control) {
        return None;
    }
    Some(text)
}

fn svc_product_of(row: &Value) -> Option<SvcProduct> {
    if !exact_keys(
        row,
        &[
            "id",
            "sku",
            "name",
            "unit",
            "priceMinor",
            "taxBps",
            "status",
            "version",
        ],
    ) {
        return None;
    }
    let id = svc_text(row, "id", 200)?;
    let sku = svc_text(row, "sku", 200)?;
    let name = svc_text(row, "name", 1024)?;
    let unit = svc_text(row, "unit", 200)?;
    let price_minor = num_req(row, "priceMinor")?;
    let tax_bps = num_req(row, "taxBps")?;
    let status = text_req(row, &["status"])?;
    let version = num_req(row, "version")?;
    if price_minor < 0
        || !(0..=10_000).contains(&tax_bps)
        || !matches!(status.as_str(), "active" | "archived")
        || version < 1
    {
        return None;
    }
    Some(SvcProduct {
        id,
        sku,
        name,
        unit,
        price_minor,
        tax_bps,
        status,
        version,
    })
}

fn svc_view_of(data: &Value, company: Option<&str>) -> Result<SvcView, SalesError> {
    let bad = || SalesError::Unavailable("malformed service catalogue".into());
    if !exact_keys(
        data,
        &[
            "companyId",
            "available",
            "contextKey",
            "currency",
            "canCreate",
            "products",
            "unavailableReason",
        ],
    ) {
        return Err(bad());
    }
    let company_id = svc_text(data, "companyId", 200).ok_or_else(bad)?;
    if company.is_some_and(|held| held != company_id) {
        return Err(bad());
    }
    let available = data
        .get("available")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let can_create = data
        .get("canCreate")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let context_key = null_text(data, "contextKey").ok_or_else(bad)?;
    if context_key
        .as_deref()
        .is_some_and(|value| value.is_empty() || value.chars().count() > 2000)
    {
        return Err(bad());
    }
    let currency = null_text(data, "currency").ok_or_else(bad)?;
    if currency.as_deref().is_some_and(|value| {
        value.is_empty() || value.chars().count() > 32 || value.chars().any(char::is_control)
    }) {
        return Err(bad());
    }
    let unavailable_reason = null_text(data, "unavailableReason").ok_or_else(bad)?;
    if unavailable_reason.as_deref().is_some_and(|value| {
        !matches!(
            value,
            "authority-required" | "purchase-required" | "sales-posting-required"
        )
    }) {
        return Err(bad());
    }
    if !available && (can_create || context_key.is_some()) {
        return Err(bad());
    }
    let rows = data
        .get("products")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 10_000)
        .ok_or_else(bad)?;
    let mut products = Vec::with_capacity(rows.len());
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let product = svc_product_of(row).ok_or_else(bad)?;
        if !ids.insert(product.id.clone()) {
            return Err(bad());
        }
        products.push(product);
    }
    Ok(SvcView {
        company_id,
        available,
        context_key,
        currency,
        can_create,
        products,
        unavailable_reason,
    })
}

fn svc_receipt_of(data: &Value, key: &str) -> Result<SvcReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed service item receipt".into());
    if !exact_keys(data, &["id", "version"]) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if id != format!("products-{key}") {
        return Err(SalesError::Unavailable(
            "service item receipt id mismatch".into(),
        ));
    }
    let version = num_req(data, "version").ok_or_else(bad)?;
    if version != 1 {
        return Err(SalesError::Unavailable(
            "service item receipt version mismatch".into(),
        ));
    }
    Ok(SvcReceipt { id, version })
}

fn svc_body(input: &SvcInput) -> Result<Value, SalesError> {
    let sku = input.sku.trim();
    if !(2..=40).contains(&sku.chars().count()) || sku.chars().any(char::is_control) {
        return Err(SalesError::Invalid(
            "Use a service code of 2 to 40 characters.".into(),
        ));
    }
    let name = input.name.trim();
    if !(2..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(SalesError::Invalid(
            "Use a service name of 2 to 160 characters.".into(),
        ));
    }
    let unit = input.unit.trim();
    let unit = if unit.is_empty() { "each" } else { unit };
    if !(1..=30).contains(&unit.chars().count()) || unit.chars().any(char::is_control) {
        return Err(SalesError::Invalid(
            "Use a unit of 1 to 30 characters.".into(),
        ));
    }
    if input.price_minor < 0 || !(0..=10_000).contains(&input.tax_bps) {
        return Err(SalesError::Invalid("Use one bounded service item.".into()));
    }
    Ok(serde_json::json!({
        "itemType": "service",
        "trackingMode": "none",
        "sku": sku,
        "name": name,
        "unit": unit,
        "price": price_wire(input.price_minor),
        "taxBps": input.tax_bps,
        "status": "active",
    }))
}

fn fu_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | '?' | '#'))
}

fn fu_text(value: &str) -> Option<String> {
    let held = value.trim();
    if (3..=2000).contains(&held.chars().count()) {
        Some(held.to_owned())
    } else {
        None
    }
}

fn fu_item_of(row: &Value) -> Option<FuItem> {
    let id = text_req(row, &["id"])?;
    let order_id = text_req(row, &["order_id"])?;
    let owner_id = text_req(row, &["owner_id"])?;
    if !fu_id_ok(&id) || !fu_id_ok(&order_id) || !fu_id_ok(&owner_id) {
        return None;
    }
    let due_date = text_req(row, &["due_date"])?;
    if !valid_date(&due_date) {
        return None;
    }
    let status = text_req(row, &["status"])?;
    if !matches!(status.as_str(), "open" | "completed" | "cancelled") {
        return None;
    }
    let version = num_req(row, "version")?;
    if version < 1 {
        return None;
    }
    let owner_eligible = match num_req(row, "owner_eligible") {
        Some(0) => false,
        Some(1) => true,
        _ => return None,
    };
    Some(FuItem {
        id,
        order_id,
        order_number: text_req(row, &["order_number"])?,
        customer_name: text_req(row, &["customer_name"])?,
        owner_id,
        owner_name: opt_text(row, "owner_name")?,
        owner_eligible,
        due_date,
        next_action: row.get("next_action")?.as_str()?.to_owned(),
        status,
        version,
    })
}

fn fu_source_of(row: &Value) -> Option<FuSource> {
    let kind = text_req(row, &["kind"])?;
    if kind != "quote" && kind != "sales" {
        return None;
    }
    Some(FuSource {
        id: text_req(row, &["id"])?,
        kind,
        number: text_req(row, &["number"])?,
        party_name: row.get("party_name")?.as_str()?.to_owned(),
        state: text_req(row, &["state"])?,
    })
}

fn fu_recipient_of(row: &Value) -> Option<FuRecipient> {
    Some(FuRecipient {
        id: text_req(row, &["id"])?,
        name: text_req(row, &["name"])?,
    })
}

fn fu_recipients_of(data: &Value) -> Option<Vec<FuRecipient>> {
    let rows = data.get("recipients")?.as_array()?;
    if rows.len() > 1000 {
        return None;
    }
    let mut out = Vec::with_capacity(rows.len());
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let held = fu_recipient_of(row)?;
        if !ids.insert(held.id.clone()) {
            return None;
        }
        out.push(held);
    }
    Some(out)
}

fn fu_view_of(data: &Value) -> Result<FuView, SalesError> {
    let bad = || SalesError::Unavailable("malformed follow-up workspace".into());
    let object = data.as_object().ok_or_else(bad)?;
    for key in ["order", "items", "recipients", "canCreate", "canManage", "userId"] {
        if !object.contains_key(key) {
            return Err(bad());
        }
    }
    let can_create = data
        .get("canCreate")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let can_manage = data
        .get("canManage")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let user_id = text_req(data, &["userId"]).ok_or_else(bad)?;
    let order = match data.get("order") {
        Some(Value::Null) => None,
        Some(row) => Some(fu_source_of(row).ok_or_else(bad)?),
        None => return Err(bad()),
    };
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 5000)
        .ok_or_else(bad)?;
    let mut items = Vec::with_capacity(rows.len());
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let item = fu_item_of(row).ok_or_else(bad)?;
        if !ids.insert(item.id.clone()) {
            return Err(bad());
        }
        items.push(item);
    }
    Ok(FuView {
        order,
        items,
        recipients: fu_recipients_of(data).ok_or_else(bad)?,
        can_create,
        can_manage,
        user_id,
    })
}

fn fu_event_of(row: &Value) -> Option<FuEvent> {
    let action = text_req(row, &["action"])?;
    if !matches!(action.as_str(), "create" | "complete" | "cancel" | "reassign") {
        return None;
    }
    let version = num_req(row, "version")?;
    if version < 1 {
        return None;
    }
    let due_date = text_req(row, &["due_date"])?;
    if !valid_date(&due_date) {
        return None;
    }
    Some(FuEvent {
        id: text_req(row, &["id"])?,
        version,
        action,
        due_date,
        reason: row.get("reason")?.as_str()?.to_owned(),
    })
}

fn fu_detail_of(data: &Value, id: &str) -> Result<FuDetail, SalesError> {
    let bad = || SalesError::Unavailable("malformed follow-up detail".into());
    let object = data.as_object().ok_or_else(bad)?;
    for key in ["row", "history", "recipients", "canComplete", "canManage"] {
        if !object.contains_key(key) {
            return Err(bad());
        }
    }
    let can_complete = data
        .get("canComplete")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let can_manage = data
        .get("canManage")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let item = fu_item_of(data.get("row").ok_or_else(bad)?).ok_or_else(bad)?;
    if item.id != id {
        return Err(SalesError::Unavailable(
            "follow-up detail id mismatch".into(),
        ));
    }
    let rows = data
        .get("history")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 5000)
        .ok_or_else(bad)?;
    let mut history = Vec::with_capacity(rows.len());
    for row in rows {
        history.push(fu_event_of(row).ok_or_else(bad)?);
    }
    Ok(FuDetail {
        item,
        history,
        recipients: fu_recipients_of(data).ok_or_else(bad)?,
        can_complete,
        can_manage,
    })
}

fn fu_receipt_of(data: &Value, id: Option<&str>, status: &str) -> Result<FuReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed follow-up receipt".into());
    if !exact_keys(data, &["id", "version", "status"]) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if id.is_some_and(|held| held != rid) {
        return Err(SalesError::Unavailable(
            "follow-up receipt id mismatch".into(),
        ));
    }
    let found = text_req(data, &["status"]).ok_or_else(bad)?;
    if found != status {
        return Err(bad());
    }
    let version = num_req(data, "version")
        .filter(|value| *value >= 1)
        .ok_or_else(bad)?;
    Ok(FuReceipt {
        id: rid,
        version,
        status: found,
    })
}

fn fu_create_body(input: &FuCreate) -> Result<Value, SalesError> {
    if !fu_id_ok(input.order_id.trim()) || !fu_id_ok(input.owner_id.trim()) {
        return Err(SalesError::Invalid(
            "A linked quotation or order and an owner are required.".into(),
        ));
    }
    let due_date = input.due_date.trim();
    if !valid_date(due_date) {
        return Err(SalesError::Invalid(
            "Use a due date (YYYY-MM-DD).".into(),
        ));
    }
    let Some(next_action) = fu_text(&input.next_action) else {
        return Err(SalesError::Invalid(
            "Describe the next action (3 to 2,000 characters).".into(),
        ));
    };
    Ok(serde_json::json!({
        "orderId": input.order_id.trim(),
        "expectedVersion": 1,
        "ownerId": input.owner_id.trim(),
        "dueDate": due_date,
        "nextAction": next_action,
    }))
}

fn fu_change_body(
    input: &FuChange,
    expected_version: i64,
) -> Result<Value, SalesError> {
    if expected_version < 1 {
        return Err(SalesError::Invalid("expected version is required".into()));
    }
    let Some(reason) = fu_text(&input.reason) else {
        return Err(SalesError::Invalid(
            "Add a reason of 3 to 2,000 characters.".into(),
        ));
    };
    let mut body = serde_json::json!({
        "action": input.action.as_str(),
        "expectedVersion": expected_version,
        "reason": reason,
    });
    match input.action {
        FuAct::Reassign => {
            let owner_id = input.owner_id.as_deref().map(str::trim).unwrap_or("");
            let due_date = input.due_date.as_deref().map(str::trim).unwrap_or("");
            if !fu_id_ok(owner_id) || !valid_date(due_date) {
                return Err(SalesError::Invalid(
                    "Reassigning needs a new owner and due date (YYYY-MM-DD).".into(),
                ));
            }
            body["ownerId"] = serde_json::json!(owner_id);
            body["dueDate"] = serde_json::json!(due_date);
        }
        _ => {
            if input.owner_id.is_some() || input.due_date.is_some() {
                return Err(SalesError::Invalid(
                    "Only reassigning changes the owner and due date.".into(),
                ));
            }
        }
    }
    Ok(body)
}

fn price_wire(minor: i64) -> String {
    format!("{}.{:02}", minor / 100, minor % 100)
}

fn price_body(input: &PriceInput, expected: Option<i64>) -> Result<Value, SalesError> {
    let name = input.name.trim();
    if !(3..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(SalesError::Invalid(
            "Use a price-list name of 3 to 160 characters.".into(),
        ));
    }
    let currency = input.currency.trim().to_ascii_uppercase();
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(SalesError::Invalid("Use a three-letter currency.".into()));
    }
    let customer = input
        .customer_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if customer.is_some_and(|value| !id_like(value)) {
        return Err(SalesError::Invalid(
            "Choose an active customer in this currency.".into(),
        ));
    }
    let from = input.valid_from.trim();
    let until = input.valid_until.trim();
    if !valid_date(from) || !valid_date(until) {
        return Err(SalesError::Invalid(
            "Use valid-from and valid-until dates (YYYY-MM-DD).".into(),
        ));
    }
    if until < from {
        return Err(SalesError::Invalid(
            "The end date must be on or after the start date.".into(),
        ));
    }
    if !(0..=10_000).contains(&input.max_bps) {
        return Err(SalesError::Invalid(
            "Use a discount limit from 0 to 10000 basis points.".into(),
        ));
    }
    if input.items.is_empty() || input.items.len() > 500 {
        return Err(SalesError::Invalid(
            "Add 1 to 500 products to this price list.".into(),
        ));
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut wire_items = Vec::with_capacity(input.items.len());
    for item in &input.items {
        let product = item.product_id.trim();
        if !id_like(product) {
            return Err(SalesError::Invalid(
                "Every price-list product must be active.".into(),
            ));
        }
        if item.price_minor < 0 || !(0..=10_000).contains(&item.tax_bps) {
            return Err(SalesError::Invalid("Use one bounded price-list request.".into()));
        }
        if !seen.insert(product) {
            return Err(SalesError::Invalid("Each product may appear once.".into()));
        }
        wire_items.push(serde_json::json!({
            "productId": product,
            "price": price_wire(item.price_minor),
            "taxBps": item.tax_bps,
        }));
    }
    let mut body = serde_json::json!({
        "name": name,
        "currency": currency,
        "customerId": customer,
        "validFrom": from,
        "validUntil": until,
        "maxAutoDiscountBps": input.max_bps,
        "items": wire_items,
    });
    if let Some(version) = expected {
        if version < 1 {
            return Err(SalesError::Invalid("expected version is required".into()));
        }
        if let Some(object) = body.as_object_mut() {
            object.insert("expectedVersion".to_owned(), serde_json::json!(version));
        }
    }
    Ok(body)
}

fn price_key_ok(key: &str) -> bool {
    valid_command_key(key) && key.chars().count() <= 100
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
            if !(3..=500).contains(&reason.chars().count()) {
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

    fn pricing_workspace<'a>(&'a self) -> Fut<'a, PriceWorkspace> {
        Box::pin(async move {
            let reply = self.get("/sales/price-list-workspace")?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| SalesError::Unavailable(error.to_string()))?;
            workspace_of(
                &root,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn create_price_list<'a>(
        &'a self,
        input: &'a PriceInput,
        key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            if !price_key_ok(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = price_body(input, None)?;
            let reply = self.post(
                "/sales/pricing",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = format!("price-list-{key}");
            price_receipt_of(&data_of(&reply.body)?, &want, "draft", 1)
        })
    }

    fn update_price_list<'a>(
        &'a self,
        id: &'a str,
        input: &'a PriceInput,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("price list id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid price list id".into()));
            }
            if expected_version < 1 {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !price_key_ok(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = price_body(input, Some(expected_version))?;
            let suffix = format!("/sales/pricing/{}/edit", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = expected_version.checked_add(1).ok_or_else(|| {
                SalesError::Unavailable("price-list receipt version mismatch".into())
            })?;
            price_receipt_of(&data_of(&reply.body)?, id, "draft", want)
        })
    }

    fn decide_price_list<'a>(
        &'a self,
        id: &'a str,
        act: PriceAct,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("price list id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid price list id".into()));
            }
            if expected_version < 1 {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !price_key_ok(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let reason = reason.trim();
            if !(5..=1000).contains(&reason.chars().count()) || !note_ok(reason, 1000) {
                return Err(SalesError::Invalid(
                    "Add a decision reason of 5 to 1,000 characters.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "action": act.as_str(),
                "reason": reason,
            });
            let suffix = format!("/sales/pricing/{}", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = expected_version.checked_add(1).ok_or_else(|| {
                SalesError::Unavailable("price-list receipt version mismatch".into())
            })?;
            let status = match act {
                PriceAct::Activate => "active",
                PriceAct::Cancel => "cancelled",
            };
            price_receipt_of(&data_of(&reply.body)?, id, status, want)
        })
    }

    fn service_view<'a>(&'a self) -> Fut<'a, SvcView> {
        Box::pin(async move {
            let reply = self.get("/commerce/sales-service-products")?;
            svc_view_of(
                &data_of(&reply.body)?,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn create_service_product<'a>(
        &'a self,
        input: &'a SvcInput,
        key: &'a str,
    ) -> Fut<'a, SvcReceipt> {
        Box::pin(async move {
            if !price_key_ok(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = svc_body(input)?;
            let reply = self.post(
                "/commerce/sales-service-products",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            svc_receipt_of(&data_of(&reply.body)?, key)
        })
    }

    fn followup_workspace<'a>(&'a self, order_id: Option<&'a str>) -> Fut<'a, FuView> {
        Box::pin(async move {
            let suffix = match order_id {
                Some(value) => {
                    let held = value.trim();
                    if !fu_id_ok(held) {
                        return Err(SalesError::Invalid(
                            "linked quotation or order is required".into(),
                        ));
                    }
                    format!("/customer-followups?orderId={}", escape(held))
                }
                None => "/customer-followups".to_owned(),
            };
            let reply = self.get(&suffix)?;
            fu_view_of(&data_of(&reply.body)?)
        })
    }

    fn followup_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<FuDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("follow-up id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid follow-up id".into()));
            }
            let suffix = format!("/customer-followups/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["CUSTOMER_FOLLOWUP_NOT_FOUND"])? else {
                return Ok(None);
            };
            Ok(Some(fu_detail_of(&data_of(&reply.body)?, id)?))
        })
    }

    fn create_followup<'a>(
        &'a self,
        input: &'a FuCreate,
        key: &'a str,
    ) -> Fut<'a, FuReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = fu_create_body(input)?;
            let reply = self.post(
                "/customer-followups",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            fu_receipt_of(&data_of(&reply.body)?, None, "open")
        })
    }

    fn change_followup<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        input: &'a FuChange,
        key: &'a str,
    ) -> Fut<'a, FuReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("follow-up id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid follow-up id".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = fu_change_body(input, expected_version)?;
            let suffix = format!("/customer-followups/{}", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            fu_receipt_of(&data_of(&reply.body)?, Some(id), input.action.status())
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
        Ok(self
            .get_detail(id, kind, missing)
            .await?
            .map(|detail| detail.doc))
    }
}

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
pub struct SeatTable {
    pub id: String,
    pub name: String,
    pub register_id: String,
    pub register_name: String,
    pub seats: i64,
    pub occupied_sale: Option<String>,
    pub occupied_number: String,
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
pub struct DayTotals {
    pub bills: i64,
    pub gross_minor: i64,
    pub discount_minor: i64,
    pub sales_minor: i64,
    pub tax_minor: i64,
    pub refund_minor: i64,
    pub refund_tax_minor: i64,
    pub net_minor: i64,
    pub net_tax_minor: i64,
    pub cost_minor: i64,
    pub waste_minor: i64,
    pub cash_variance_minor: i64,
    pub room_charge_minor: i64,
    pub received: Vec<(String, i64)>,
    pub returned: Vec<(String, i64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayBlocker {
    pub code: String,
    pub id: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayReport {
    pub company_id: String,
    pub branch_id: String,
    pub business_date: String,
    pub currency: String,
    pub totals: DayTotals,
    pub blockers: Vec<DayBlocker>,
    pub digest: String,
    pub can_prepare: bool,
    pub can_confirm: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayClose {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub business_date: String,
    pub currency: String,
    pub state: String,
    pub prepared_by: String,
    pub confirmed_by: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayClosePage {
    pub items: Vec<DayClose>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsRegister {
    pub id: String,
    pub name: String,
    pub mode: String,
    pub active: bool,
    pub warehouse_id: String,
    pub warehouse_name: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogItem {
    pub id: String,
    pub name: String,
    pub sku: String,
    pub kind: String,
    pub station: String,
    pub category: String,
    pub barcode: Option<String>,
    pub tax_inclusive: bool,
    pub enabled: bool,
    pub configured: bool,
    pub catalog_version: i64,
    pub recipe_json: String,
    pub modifiers_json: String,
    pub register_ids: Vec<String>,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub product_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsPage {
    pub company_id: String,
    pub currency: String,
    pub timezone: String,
    pub settings_version: i64,
    pub registers: Vec<SettingsRegister>,
    pub items: Vec<CatalogItem>,
    pub can_configure: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEdit {
    pub product_id: String,
    pub expected_version: i64,
    pub kind: String,
    pub station: String,
    pub category: String,
    pub barcode: String,
    pub tax_inclusive: bool,
    pub enabled: bool,
    pub register_ids: Option<Vec<String>>,
    pub recipe_json: String,
    pub modifiers_json: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpsPage {
    pub company_id: String,
    pub enabled: bool,
    pub cashier_discount_bps: i64,
    pub schedules_json: String,
    pub policy_json: String,
    pub version: i64,
    pub can_configure: bool,
    pub can_accounting: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServicePolicy {
    pub enabled: bool,
    pub rate_bps: i64,
    pub minimum_guests: i64,
    pub base: String,
    pub rounding: String,
    pub dine_in_only: bool,
    pub tax_bps: i64,
    pub tax_inclusive: bool,
    pub revenue_account_id: Option<String>,
    pub substitutions_enabled: bool,
    pub substitution_price_minor: i64,
    pub provenance: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PosError {
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for PosError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PosError::Unauthorized => write!(f, "unauthorized"),
            PosError::Forbidden => write!(f, "forbidden"),
            PosError::NotFound => write!(f, "not found"),
            PosError::Conflict(message) => write!(f, "conflict: {message}"),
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
    fn list_tables<'a>(&'a self) -> Fut<'a, Vec<SeatTable>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Table floor is unavailable in this port.".to_owned(),
            ))
        })
    }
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
    fn create_sale_seated<'a>(
        &'a self,
        shift: &'a str,
        table: &'a str,
        guests: i64,
        currency: Option<&'a str>,
        nonce: &'a str,
    ) -> Fut<'a, String> {
        let _ = (shift, table, guests, currency, nonce);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Seated sale creation is not available on this connection.".to_owned(),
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
    fn cancel_sale<'a>(&'a self, sale: &'a str, version: i64) -> Fut<'a, ()> {
        let _ = (sale, version);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Sale cancellation is not available on this connection.".to_owned(),
            ))
        })
    }
    fn set_sale_guests<'a>(&'a self, sale: &'a str, version: i64, guests: i64) -> Fut<'a, ()> {
        let _ = (sale, version, guests);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Guest updates are not available on this connection.".to_owned(),
            ))
        })
    }
    fn move_sale_table<'a>(&'a self, sale: &'a str, version: i64, table: &'a str) -> Fut<'a, ()> {
        let _ = (sale, version, table);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Table moves are not available on this connection.".to_owned(),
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
    fn get_day_report<'a>(
        &'a self,
        _branch: &'a str,
        _date: &'a str,
    ) -> Fut<'a, Option<DayReport>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Day report is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn list_day_closes<'a>(&'a self) -> Fut<'a, DayClosePage> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Day closes are unavailable in this port.".to_owned(),
            ))
        })
    }
    fn prepare_day<'a>(&'a self, _branch: &'a str, _date: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Preparing the day close is not available on this connection.".to_owned(),
            ))
        })
    }
    fn confirm_day<'a>(&'a self, _id: &'a str, _version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Confirming the day close is not available on this connection.".to_owned(),
            ))
        })
    }
    fn get_settings<'a>(&'a self) -> Fut<'a, SettingsPage> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "POS settings are unavailable in this port.".to_owned(),
            ))
        })
    }
    fn save_register<'a>(
        &'a self,
        _id: Option<&'a str>,
        _warehouse: &'a str,
        _name: &'a str,
        _mode: &'a str,
        _active: bool,
        _version: i64,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Saving the sales point is not available on this connection.".to_owned(),
            ))
        })
    }
    fn save_catalog<'a>(&'a self, _edit: &'a CatalogEdit) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Saving the menu item is not available on this connection.".to_owned(),
            ))
        })
    }
    fn create_table<'a>(
        &'a self,
        _register: &'a str,
        _name: &'a str,
        _seats: i64,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Adding a table is not available on this connection.".to_owned(),
            ))
        })
    }
    fn get_ops<'a>(&'a self) -> Fut<'a, OpsPage> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Operations settings are unavailable in this port.".to_owned(),
            ))
        })
    }
    fn save_ops<'a>(&'a self, _enabled: bool, _discount_bps: i64, _version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Saving operations settings is not available on this connection.".to_owned(),
            ))
        })
    }
    fn save_schedules<'a>(&'a self, _profiles_json: &'a str, _version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Saving menu schedules is not available on this connection.".to_owned(),
            ))
        })
    }
    fn save_policy<'a>(&'a self, _policy: &'a ServicePolicy, _version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Saving the service policy is not available on this connection.".to_owned(),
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

    fn report_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/day-report{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get_report(&self, suffix: &str) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.report_url(suffix), &self.send_headers())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn day_cmd_url(&self, operation: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/day/{}",
            self.base,
            escape(&self.slug),
            escape(operation)
        )
    }

    fn post_day(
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
            .post(&self.day_cmd_url(operation), &headers, &body.to_string())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn closes_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/day-closes",
            self.base,
            escape(&self.slug)
        )
    }

    fn post_closes(&self) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let reply = self
            .transport
            .post(&self.closes_url(), &headers, "{}")
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn settings_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/catalogue-settings",
            self.base,
            escape(&self.slug)
        )
    }

    fn get_settings_reply(&self) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.settings_url(), &self.send_headers())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn backoffice_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/backoffice-workspace{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get_backoffice(&self, suffix: &str) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.backoffice_url(suffix), &self.send_headers())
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
        409 => PosError::Conflict(message),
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
        quantity_milli: present_minor(row, &["quantity_milli", "quantityMilli"])?,
        returned_milli: present_minor(row, &["returned_milli", "returnedMilli"])?,
        price_minor: present_minor(row, &["price_minor", "priceMinor"])?,
        discount_minor: present_minor(row, &["discount_minor", "discountMinor"])?,
        subtotal_minor: present_minor(row, &["subtotal_minor", "subtotalMinor"])?,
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
        amount_minor: present_minor(row, &["amount_minor", "amountMinor"])?,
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
        amount_minor: present_minor(row, &["amount_minor", "amountMinor"])?,
        refunded_minor: present_minor(row, &["refunded_minor", "refundedMinor"])?,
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

fn present_minor(row: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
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
        total_minor: present_minor(row, &["total_minor", "totalMinor"])?,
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
        opening_minor: present_minor(row, &["opening_minor", "openingMinor"])?,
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

fn seated_receipt(
    body: &str,
    shift: &str,
    table: &str,
    guests: i64,
    currency: Option<&str>,
    nonce: &str,
) -> Result<String, PosError> {
    let id = create_receipt(body, shift, guests, "dine_in", currency, nonce)?;
    let data = data_of(body)?;
    for key in ["tableId", "table_id"] {
        if let Some(found) = data.get(key) {
            if found.as_str() != Some(table) {
                return Err(PosError::Unavailable(
                    "seated sale receipt mismatch".to_owned(),
                ));
            }
        }
    }
    Ok(id)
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

fn refund_receipt(body: &str, sale: &str) -> Result<(), PosError> {
    let data = data_of(body)?;
    let mismatch = || PosError::Unavailable("refund receipt mismatch".to_owned());
    if !data.is_object() {
        return Err(mismatch());
    }
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if id.is_empty() {
        return Err(mismatch());
    }
    for key in ["state", "status"] {
        if let Some(found) = data.get(key) {
            if found.as_str() != Some("requested") {
                return Err(mismatch());
            }
        }
    }
    for key in ["saleId", "sale_id"] {
        if let Some(found) = data.get(key) {
            if found.as_str() != Some(sale) {
                return Err(mismatch());
            }
        }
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

fn valid_branch_ref(value: &str) -> bool {
    (1..=200).contains(&value.chars().count())
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

fn valid_business_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if value.chars().count() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let number = |slice: &[u8]| {
        slice
            .iter()
            .fold(0_u32, |total, byte| total * 10 + u32::from(byte - b'0'))
    };
    let year = number(&bytes[0..4]);
    let month = number(&bytes[5..7]);
    let day = number(&bytes[8..10]);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    day > 0 && day <= max
}

fn day_inputs(branch: &str, date: &str) -> Result<(), PosError> {
    if branch.is_empty() {
        return Err(PosError::Invalid("branch id is required".into()));
    }
    if !valid_branch_ref(branch) {
        return Err(PosError::Invalid("Review the branch.".into()));
    }
    if !valid_business_date(date) {
        return Err(PosError::Invalid("Review the business date.".into()));
    }
    Ok(())
}

fn day_blocker_of(row: &Value) -> Option<DayBlocker> {
    if !row.is_object() {
        return None;
    }
    let code = row.get("code")?.as_str()?;
    let message = row.get("message")?.as_str()?;
    if code.is_empty() || message.is_empty() {
        return None;
    }
    Some(DayBlocker {
        code: code.to_owned(),
        id: text_of(row, &["id"]),
        message: message.to_owned(),
    })
}

fn day_methods_of(totals: &Value, key: &str) -> Option<Vec<(String, i64)>> {
    let object = totals.get(key)?.as_object()?;
    let mut out = Vec::new();
    for (method, amount) in object {
        out.push((method.clone(), amount.as_i64()?));
    }
    Some(out)
}

fn day_totals_of(data: &Value) -> Option<DayTotals> {
    let totals = data.get("totals")?;
    if !totals.is_object() {
        return None;
    }
    Some(DayTotals {
        bills: totals.get("bills")?.as_i64()?,
        gross_minor: totals.get("grossMinor")?.as_i64()?,
        discount_minor: totals.get("discountMinor")?.as_i64()?,
        sales_minor: totals.get("salesMinor")?.as_i64()?,
        tax_minor: totals.get("taxMinor")?.as_i64()?,
        refund_minor: totals.get("refundMinor")?.as_i64()?,
        refund_tax_minor: totals.get("refundTaxMinor")?.as_i64()?,
        net_minor: totals.get("netMinor")?.as_i64()?,
        net_tax_minor: totals.get("netTaxMinor")?.as_i64()?,
        cost_minor: totals.get("costMinor")?.as_i64()?,
        waste_minor: totals.get("wasteMinor")?.as_i64()?,
        cash_variance_minor: totals.get("cashVarianceMinor")?.as_i64()?,
        room_charge_minor: totals.get("roomChargeMinor")?.as_i64()?,
        received: day_methods_of(totals, "received")?,
        returned: day_methods_of(totals, "returned")?,
    })
}

fn day_report_of(
    body: &str,
    branch: &str,
    date: &str,
    company: Option<&str>,
) -> Result<DayReport, PosError> {
    let malformed = || PosError::Unavailable("malformed day report".to_owned());
    let root: Value =
        serde_json::from_str(body).map_err(|error| PosError::Unavailable(error.to_string()))?;
    let data = root
        .get("data")
        .ok_or_else(|| PosError::Unavailable("missing data envelope".into()))?;
    if !data.is_object() {
        return Err(malformed());
    }
    let company_id = data
        .get("companyId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if company_id.is_empty() {
        return Err(malformed());
    }
    if company.is_some_and(|want| company_id != want) {
        return Err(PosError::Unavailable("day report company mismatch".to_owned()));
    }
    let branch_id = data
        .get("branchId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if branch_id != branch {
        return Err(PosError::Unavailable("day report branch mismatch".to_owned()));
    }
    let business_date = data
        .get("businessDate")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if business_date != date {
        return Err(PosError::Unavailable("day report date mismatch".to_owned()));
    }
    let currency = data
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !(currency.chars().count() == 3 && currency.bytes().all(|byte| byte.is_ascii_uppercase())) {
        return Err(PosError::Unavailable("malformed day report currency".to_owned()));
    }
    let totals = day_totals_of(data)
        .ok_or_else(|| PosError::Unavailable("malformed day totals".to_owned()))?;
    let mut blockers = Vec::new();
    for row in rows_of(data.get("blockers"), "day blockers")? {
        blockers.push(
            day_blocker_of(row)
                .ok_or_else(|| PosError::Unavailable("malformed day blocker".to_owned()))?,
        );
    }
    let digest = data.get("digest").and_then(Value::as_str).unwrap_or_default();
    if digest.is_empty() {
        return Err(malformed());
    }
    let context = root.get("context").cloned().unwrap_or(Value::Null);
    Ok(DayReport {
        company_id: company_id.to_owned(),
        branch_id: branch_id.to_owned(),
        business_date: business_date.to_owned(),
        currency: currency.to_owned(),
        totals,
        blockers,
        digest: digest.to_owned(),
        can_prepare: perm_of(&context, "pos.approve") && perm_of(&context, "pos.reports"),
        can_confirm: perm_of(&context, "finance.approve") && perm_of(&context, "pos.reports"),
    })
}

fn day_close_of(row: &Value, company: Option<&str>) -> Option<DayClose> {
    if !row.is_object() {
        return None;
    }
    let id = row.get("id")?.as_str()?;
    if id.is_empty() || id.chars().count() > 200 {
        return None;
    }
    let company_id = text_of(row, &["company_id", "companyId"]);
    if company_id.is_empty() || company.is_some_and(|want| company_id != want) {
        return None;
    }
    let branch_id = text_of(row, &["branch_id", "branchId"]);
    if !valid_branch_ref(&branch_id) {
        return None;
    }
    let business_date = text_of(row, &["business_date", "businessDate"]);
    if !valid_business_date(&business_date) {
        return None;
    }
    let currency = text_of(row, &["currency"]);
    if !(currency.chars().count() == 3 && currency.bytes().all(|byte| byte.is_ascii_uppercase())) {
        return None;
    }
    let state = text_of(row, &["state"]);
    if !matches!(state.as_str(), "prepared" | "confirmed") {
        return None;
    }
    let prepared_by = text_of(row, &["prepared_by", "preparedBy"]);
    if prepared_by.is_empty() {
        return None;
    }
    let confirmed_by = text_of(row, &["confirmed_by", "confirmedBy"]);
    let version = match row.get("version") {
        Some(Value::String(text)) => text.parse::<i64>().ok()?,
        Some(found) => found.as_i64()?,
        None => return None,
    };
    if version < 1 {
        return None;
    }
    Some(DayClose {
        id: id.to_owned(),
        company_id,
        branch_id,
        business_date,
        currency,
        state,
        prepared_by,
        confirmed_by: (!confirmed_by.is_empty()).then_some(confirmed_by),
        version,
    })
}

fn closes_page_of(body: &str, company: Option<&str>) -> Result<DayClosePage, PosError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PosError::Unavailable(error.to_string()))?;
    let mut items = Vec::new();
    for row in rows_of(root.get("rows"), "day closes")? {
        items.push(
            day_close_of(row, company)
                .ok_or_else(|| PosError::Unavailable("malformed day close row".to_owned()))?,
        );
    }
    Ok(DayClosePage {
        items,
        next_cursor: None,
    })
}

fn prepare_receipt(body: &str) -> Result<String, PosError> {
    let data = data_of(body)?;
    let mismatch = || PosError::Unavailable("day preparation receipt mismatch".to_owned());
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if id.is_empty() || id.chars().count() > 200 {
        return Err(mismatch());
    }
    if data.get("state").and_then(Value::as_str) != Some("prepared") {
        return Err(mismatch());
    }
    Ok(id.to_owned())
}

fn confirm_receipt(body: &str, id: &str) -> Result<(), PosError> {
    let data = data_of(body)?;
    let found = data.get("id").and_then(Value::as_str).unwrap_or_default();
    let state = data.get("state").and_then(Value::as_str).unwrap_or_default();
    if found == id && state == "confirmed" {
        return Ok(());
    }
    Err(PosError::Unavailable("day confirmation receipt mismatch".to_owned()))
}

fn perm_any_of(data: &Value, key: &str) -> bool {
    match data.get("permissions") {
        Some(Value::Array(list)) => list
            .iter()
            .any(|entry| entry.as_str() == Some(key)),
        Some(_) => perm_of(data, key),
        None => false,
    }
}

fn bool_of(row: &Value, keys: &[&str]) -> bool {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_bool))
        .unwrap_or(false)
}

fn settings_register_of(row: &Value) -> Option<SettingsRegister> {
    let id = row.get("id")?.as_str()?.to_owned();
    if id.is_empty() || id.chars().count() > 200 {
        return None;
    }
    let mode = text_of(row, &["mode"]);
    if !matches!(mode.as_str(), "retail" | "restaurant") {
        return None;
    }
    let warehouse_id = text_of(row, &["warehouse_id", "warehouseId"]);
    if warehouse_id.is_empty() || warehouse_id.chars().count() > 200 {
        return None;
    }
    let name = text_of(row, &["name"]);
    let version = minor_of(row, &["version"]);
    if version < 0 {
        return None;
    }
    Some(SettingsRegister {
        id: id.clone(),
        name: if name.is_empty() { id } else { name },
        mode,
        active: bool_of(row, &["active"]),
        warehouse_id,
        warehouse_name: text_of(row, &["warehouse_name", "warehouseName"]),
        version,
    })
}

fn catalog_item_of(row: &Value, company: &str) -> Option<CatalogItem> {
    let id = row.get("id")?.as_str()?.to_owned();
    if id.is_empty() || id.chars().count() > 200 {
        return None;
    }
    if text_of(row, &["company_id", "companyId"]) != company {
        return None;
    }
    let kind = text_of(row, &["kind"]);
    if !matches!(kind.as_str(), "stock" | "recipe" | "service") {
        return None;
    }
    let station = text_of(row, &["station"]);
    let category = text_of(row, &["category"]);
    if station.chars().count() > 100 || category.chars().count() > 100 {
        return None;
    }
    let barcode = match row.get("barcode").and_then(Value::as_str) {
        Some(text) if !text.is_empty() && text.chars().count() <= 100 => Some(text.trim().to_owned()),
        None => None,
        _ => return None,
    };
    let catalog_version = minor_of(row, &["catalog_version", "catalogVersion"]);
    if catalog_version < 0 {
        return None;
    }
    let recipe_json = {
        let text = text_of(row, &["recipe_json", "recipeJson"]);
        let text = if text.is_empty() { "[]" } else { text.as_str() };
        if !serde_json::from_str::<Value>(text).map(|value| value.is_array()).unwrap_or(false) {
            return None;
        }
        text.to_owned()
    };
    let modifiers_json = {
        let text = text_of(row, &["modifiers_json", "modifiersJson"]);
        let text = if text.is_empty() { "[]" } else { text.as_str() };
        let parsed = serde_json::from_str::<Value>(text).ok()?;
        if !parsed.is_array() && !parsed.is_object() {
            return None;
        }
        text.to_owned()
    };
    let register_ids = {
        let text = text_of(row, &["register_ids_json", "registerIdsJson", "register_ids"]);
        let text = if text.is_empty() { "[]" } else { text.as_str() };
        let parsed = serde_json::from_str::<Value>(text).ok()?;
        let list = parsed.as_array()?;
        if list.len() > 100 {
            return None;
        }
        let mut ids = Vec::new();
        for entry in list {
            let entry = entry.as_str()?;
            if entry.is_empty() || entry.chars().count() > 200 {
                return None;
            }
            ids.push(entry.to_owned());
        }
        ids
    };
    let name = text_of(row, &["name"]);
    let sku = text_of(row, &["sku"]);
    Some(CatalogItem {
        name: if !name.is_empty() {
            name
        } else if !sku.is_empty() {
            sku.clone()
        } else {
            id.clone()
        },
        id,
        sku,
        kind,
        station,
        category,
        barcode,
        tax_inclusive: bool_of(row, &["tax_inclusive", "taxInclusive"]),
        enabled: bool_of(row, &["enabled"]),
        configured: bool_of(row, &["configured"]),
        catalog_version,
        recipe_json,
        modifiers_json,
        register_ids,
        price_minor: minor_of(row, &["price_minor", "priceMinor"]),
        tax_bps: minor_of(row, &["tax_bps", "taxBps"]),
        product_version: minor_of(row, &["version"]),
    })
}

fn settings_page_of(body: &str, company: Option<&str>) -> Result<SettingsPage, PosError> {
    let malformed = || PosError::Unavailable("malformed POS settings".to_owned());
    let root: Value =
        serde_json::from_str(body).map_err(|error| PosError::Unavailable(error.to_string()))?;
    let data = root
        .get("data")
        .ok_or_else(|| PosError::Unavailable("missing data envelope".into()))?;
    if !data.is_object() {
        return Err(malformed());
    }
    let company_id = data
        .get("companyId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if company_id.is_empty() || company_id.chars().count() > 200 {
        return Err(malformed());
    }
    if company.is_some_and(|want| company_id != want) {
        return Err(PosError::Unavailable(
            "POS settings company mismatch".to_owned(),
        ));
    }
    let currency = data.get("currency").and_then(Value::as_str).unwrap_or_default();
    if !(currency.chars().count() == 3 && currency.bytes().all(|byte| byte.is_ascii_uppercase()))
    {
        return Err(malformed());
    }
    let timezone = data.get("timezone").and_then(Value::as_str).unwrap_or_default();
    if timezone.is_empty() || timezone.chars().count() > 100 {
        return Err(malformed());
    }
    let settings_version = data
        .get("settingsVersion")
        .and_then(Value::as_i64)
        .or_else(|| data.get("settings_version").and_then(Value::as_i64))
        .ok_or_else(malformed)?;
    if settings_version < 0 {
        return Err(malformed());
    }
    let mut registers = Vec::new();
    for row in rows_of(data.get("registers"), "sales points")? {
        let register = settings_register_of(row)
            .ok_or_else(|| PosError::Unavailable("malformed sales point".to_owned()))?;
        if registers.iter().any(|seen: &SettingsRegister| seen.id == register.id) {
            return Err(PosError::Unavailable("malformed sales point".to_owned()));
        }
        registers.push(register);
    }
    let mut items = Vec::new();
    for row in rows_of(data.get("products"), "catalogue items")? {
        let item = catalog_item_of(row, company_id)
            .ok_or_else(|| PosError::Unavailable("malformed catalogue item".to_owned()))?;
        if items.iter().any(|seen: &CatalogItem| seen.id == item.id) {
            return Err(PosError::Unavailable("malformed catalogue item".to_owned()));
        }
        items.push(item);
    }
    let context = root.get("context").cloned().unwrap_or(Value::Null);
    Ok(SettingsPage {
        company_id: company_id.to_owned(),
        currency: currency.to_owned(),
        timezone: timezone.to_owned(),
        settings_version,
        registers,
        items,
        can_configure: perm_any_of(&context, "pos.configure"),
    })
}

fn register_save_receipt(
    body: &str,
    id: Option<&str>,
    version: i64,
) -> Result<String, PosError> {
    let data = data_of(body)?;
    let mismatch = || PosError::Unavailable("sales point receipt mismatch".to_owned());
    let found = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if found.is_empty() || found.chars().count() > 200 {
        return Err(mismatch());
    }
    if id.is_some_and(|want| found != want) {
        return Err(mismatch());
    }
    if data.get("version").and_then(Value::as_i64) != version.checked_add(1) {
        return Err(mismatch());
    }
    Ok(found.to_owned())
}

fn catalog_save_receipt(body: &str, product: &str, version: i64) -> Result<(), PosError> {
    let data = data_of(body)?;
    let found = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if found == product && data.get("version").and_then(Value::as_i64) == version.checked_add(1) {
        return Ok(());
    }
    Err(PosError::Unavailable("catalogue receipt mismatch".to_owned()))
}

fn table_receipt(body: &str) -> Result<String, PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if id.is_empty() || id.chars().count() > 200 {
        return Err(PosError::Unavailable("table receipt mismatch".to_owned()));
    }
    Ok(id.to_owned())
}

fn profile_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 80
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn local_time_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    value.chars().count() == 5
        && bytes[2] == b':'
        && [bytes[0], bytes[1], bytes[3], bytes[4]]
            .iter()
            .all(u8::is_ascii_digit)
        && (bytes[0] - b'0') * 10 + (bytes[1] - b'0') <= 23
        && (bytes[3] - b'0') * 10 + (bytes[4] - b'0') <= 59
}

fn clean_text(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.trim().chars().count())
        && !value.chars().any(char::is_control)
}

fn schedules_value(text: &str) -> Option<Value> {
    if text.chars().count() > 32768 {
        return None;
    }
    let parsed: Value = serde_json::from_str(text).ok()?;
    let profiles = parsed.as_object()?;
    if profiles.len() > 20 {
        return None;
    }
    for (id, rule) in profiles {
        if !profile_id_ok(id) {
            return None;
        }
        let fields = rule.as_object()?;
        if !fields.keys().all(|key| {
            matches!(
                key.as_str(),
                "availableFromLocal"
                    | "availableUntilLocal"
                    | "daysOfWeek"
                    | "demoDefault"
                    | "provenance"
                    | "disabled"
            )
        }) {
            return None;
        }
        let from = fields.get("availableFromLocal");
        let until = fields.get("availableUntilLocal");
        let valid_time = |field: Option<&Value>| {
            field.is_none()
                || field
                    .and_then(Value::as_str)
                    .is_some_and(|time| local_time_ok(time))
        };
        if !valid_time(from) || !valid_time(until) {
            return None;
        }
        if from.is_some() && from == until {
            return None;
        }
        if let Some(days) = fields.get("daysOfWeek") {
            let days = days.as_array()?;
            let mut seen: Vec<&str> = Vec::new();
            if days.is_empty() || days.len() > 7 {
                return None;
            }
            for day in days {
                let day = day.as_str()?;
                if !matches!(day, "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")
                    || seen.contains(&day)
                {
                    return None;
                }
                seen.push(day);
            }
        }
        let demo = fields.get("demoDefault").and_then(Value::as_bool);
        if fields.contains_key("demoDefault") && demo.is_none() {
            return None;
        }
        if fields.contains_key("disabled")
            && fields.get("disabled").and_then(Value::as_bool).is_none()
        {
            return None;
        }
        match fields.get("provenance") {
            Some(text) => {
                if !text.as_str().is_some_and(|note| clean_text(note, 1, 500)) {
                    return None;
                }
            }
            None => {
                if demo == Some(true) {
                    return None;
                }
            }
        }
    }
    Some(parsed)
}

fn policy_read_ok(text: &str) -> bool {
    let Some(value) = serde_json::from_str::<Value>(text).ok() else {
        return false;
    };
    let Some(fields) = value.as_object() else {
        return false;
    };
    let int_in = |key: &str, low: i64, high: i64| {
        fields
            .get(key)
            .and_then(Value::as_i64)
            .is_some_and(|number| (low..=high).contains(&number))
    };
    let flag = |key: &str| fields.get(key).and_then(Value::as_bool).is_some();
    fields.get("version").and_then(Value::as_i64) == Some(1)
        && flag("enabled")
        && int_in("rateBps", 0, 10000)
        && int_in("minimumGuests", 1, 100)
        && matches!(
            fields.get("base").and_then(Value::as_str),
            Some("net_items_excluding_tax" | "net_items_including_tax")
        )
        && matches!(
            fields.get("rounding").and_then(Value::as_str),
            Some("half_up" | "down")
        )
        && flag("dineInOnly")
        && int_in("taxBps", 0, 10000)
        && flag("taxInclusive")
        && flag("substitutionsEnabled")
        && int_in("substitutionPriceMinor", 0, 9007199254740991)
        && flag("demoDefault")
        && fields
            .get("provenance")
            .and_then(Value::as_str)
            .is_some_and(|note| clean_text(note, 1, 500))
        && fields.get("revenueAccountId").is_none_or(|account| {
            account.is_null()
                || account
                    .as_str()
                    .is_some_and(|id| clean_text(id, 1, 200))
        })
}

fn ops_page_of(body: &str, company: Option<&str>) -> Result<OpsPage, PosError> {
    let malformed = || PosError::Unavailable("malformed POS settings".to_owned());
    let root: Value =
        serde_json::from_str(body).map_err(|error| PosError::Unavailable(error.to_string()))?;
    let data = root
        .get("data")
        .ok_or_else(|| PosError::Unavailable("missing data envelope".into()))?;
    if !data.is_object() {
        return Err(malformed());
    }
    let company_id = data
        .get("companyId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if company_id.is_empty() || company_id.chars().count() > 200 {
        return Err(malformed());
    }
    if company.is_some_and(|want| company_id != want) {
        return Err(PosError::Unavailable(
            "POS settings company mismatch".to_owned(),
        ));
    }
    let settings = data
        .get("settings")
        .filter(|value| value.is_object())
        .ok_or_else(|| PosError::Unavailable("missing settings".to_owned()))?;
    if settings
        .get("company_id")
        .and_then(Value::as_str)
        .is_some_and(|owner| owner != company_id)
    {
        return Err(PosError::Unavailable(
            "POS settings company mismatch".to_owned(),
        ));
    }
    let enabled = settings
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let discount = settings
        .get("cashier_discount_bps")
        .and_then(Value::as_i64)
        .ok_or_else(malformed)?;
    if !(0..=10000).contains(&discount) {
        return Err(malformed());
    }
    let version = settings
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(malformed)?;
    if version < 0 {
        return Err(malformed());
    }
    let schedules_json = settings
        .get("catalogue_schedules_json")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if schedules_value(&schedules_json).is_none() {
        return Err(PosError::Unavailable("malformed menu schedules".to_owned()));
    }
    let policy_json = settings
        .get("service_policy_json")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if !policy_read_ok(&policy_json) {
        return Err(PosError::Unavailable("malformed service policy".to_owned()));
    }
    let context = root.get("context").cloned().unwrap_or(Value::Null);
    Ok(OpsPage {
        company_id: company_id.to_owned(),
        enabled,
        cashier_discount_bps: discount,
        schedules_json,
        policy_json,
        version,
        can_configure: perm_any_of(data, "pos.configure")
            || perm_any_of(&context, "pos.configure"),
        can_accounting: perm_any_of(data, "pos.accounting.prepare")
            || perm_any_of(&context, "pos.accounting.prepare"),
    })
}

fn ops_receipt(body: &str, company: Option<&str>, version: i64) -> Result<(), PosError> {
    let data = data_of(body)?;
    let mismatch = || PosError::Unavailable("operations settings receipt mismatch".to_owned());
    let found = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if found.is_empty() || found.chars().count() > 200 {
        return Err(mismatch());
    }
    if company.is_some_and(|want| found != want) {
        return Err(mismatch());
    }
    if data.get("version").and_then(Value::as_i64) != version.checked_add(1) {
        return Err(mismatch());
    }
    Ok(())
}

fn policy_receipt(body: &str, company: Option<&str>, version: i64) -> Result<(), PosError> {
    let data = data_of(body)?;
    let mismatch = || PosError::Unavailable("service policy receipt mismatch".to_owned());
    let found = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if found.is_empty() || found.chars().count() > 200 {
        return Err(mismatch());
    }
    if company.is_some_and(|want| found != want) {
        return Err(mismatch());
    }
    if data.get("version").and_then(Value::as_i64) != version.checked_add(1) {
        return Err(mismatch());
    }
    if data.get("state").and_then(Value::as_str) != Some("prepared") {
        return Err(mismatch());
    }
    Ok(())
}

fn ops_version(version: i64) -> Result<(), PosError> {
    if version < 1 || version == i64::MAX {
        return Err(PosError::Invalid("Review the settings version.".into()));
    }
    Ok(())
}

fn policy_body(policy: &ServicePolicy) -> Result<Value, PosError> {
    let invalid = || PosError::Invalid("Review the service policy.".to_owned());
    if !(0..=10000).contains(&policy.rate_bps)
        || !(1..=100).contains(&policy.minimum_guests)
        || !(0..=10000).contains(&policy.tax_bps)
        || !(0..=9007199254740991).contains(&policy.substitution_price_minor)
        || !clean_text(&policy.provenance, 1, 500)
        || !matches!(
            policy.base.as_str(),
            "net_items_excluding_tax" | "net_items_including_tax"
        )
        || !matches!(policy.rounding.as_str(), "half_up" | "down")
    {
        return Err(invalid());
    }
    if let Some(account) = &policy.revenue_account_id {
        if !clean_text(account, 1, 200) {
            return Err(invalid());
        }
    }
    if policy.enabled && policy.revenue_account_id.is_none() {
        return Err(PosError::Invalid(
            "Choose a revenue account for the service charge.".into(),
        ));
    }
    Ok(serde_json::json!({
        "version": 1,
        "enabled": policy.enabled,
        "rateBps": policy.rate_bps,
        "minimumGuests": policy.minimum_guests,
        "base": policy.base,
        "rounding": policy.rounding,
        "dineInOnly": policy.dine_in_only,
        "taxBps": policy.tax_bps,
        "taxInclusive": policy.tax_inclusive,
        "revenueAccountId": policy.revenue_account_id,
        "substitutionsEnabled": policy.substitutions_enabled,
        "substitutionPriceMinor": policy.substitution_price_minor,
        "demoDefault": false,
        "provenance": policy.provenance.trim()
    }))
}

fn catalog_edit_body(edit: &CatalogEdit) -> Result<Value, PosError> {
    if edit.product_id.is_empty() || edit.product_id.chars().count() > 200 {
        return Err(PosError::Invalid("product id is required".into()));
    }
    if edit.expected_version < 0 || edit.expected_version == i64::MAX {
        return Err(PosError::Invalid("Review the catalogue version.".into()));
    }
    if !matches!(edit.kind.as_str(), "stock" | "recipe" | "service") {
        return Err(PosError::Invalid("Review the menu kind.".into()));
    }
    if edit.station.is_empty() || edit.station.chars().count() > 100 {
        return Err(PosError::Invalid("Review the menu station.".into()));
    }
    let barcode = edit.barcode.trim();
    if edit.category.chars().count() > 100 || barcode.chars().count() > 100 {
        return Err(PosError::Invalid("Review the menu labels.".into()));
    }
    let recipe: Value = serde_json::from_str(&edit.recipe_json)
        .map_err(|_| PosError::Invalid("Review the recipe ingredients.".into()))?;
    let parts = recipe
        .as_array()
        .filter(|parts| parts.len() <= 50)
        .ok_or_else(|| PosError::Invalid("Review the recipe ingredients.".into()))?;
    if parts.is_empty() && edit.kind == "recipe" {
        return Err(PosError::Invalid("Enter recipe ingredients.".into()));
    }
    for part in parts {
        let valid = part.is_object()
            && part
                .get("productId")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty() && id.chars().count() <= 200)
            && part
                .get("quantityMilli")
                .and_then(Value::as_i64)
                .is_some_and(|qty| (1..=999_999_999).contains(&qty));
        if !valid {
            return Err(PosError::Invalid("Review the recipe ingredients.".into()));
        }
    }
    let modifiers: Value = serde_json::from_str(&edit.modifiers_json)
        .map_err(|_| PosError::Invalid("Review the menu options.".into()))?;
    let modifiers_ok = match &modifiers {
        Value::Array(choices) => choices.len() <= 30,
        Value::Object(_) => {
            modifiers.get("version").and_then(Value::as_i64) == Some(2)
                && modifiers
                    .get("groups")
                    .and_then(Value::as_array)
                    .is_some_and(|groups| groups.len() <= 30)
        }
        _ => false,
    };
    if !modifiers_ok {
        return Err(PosError::Invalid("Review the menu options.".into()));
    }
    let mut body = serde_json::json!({
        "productId": edit.product_id,
        "barcode": barcode,
        "category": edit.category,
        "kind": edit.kind,
        "station": edit.station,
        "recipe": recipe,
        "modifiers": modifiers,
        "taxInclusive": edit.tax_inclusive,
        "enabled": edit.enabled,
        "expectedVersion": edit.expected_version
    });
    if let Some(ids) = &edit.register_ids {
        if ids.len() > 100 {
            return Err(PosError::Invalid(
                "Review the register selections.".into(),
            ));
        }
        let mut seen: Vec<&str> = Vec::new();
        for id in ids {
            if id.is_empty() || id.chars().count() > 200 || seen.contains(&id.as_str()) {
                return Err(PosError::Invalid(
                    "Review the register selections.".into(),
                ));
            }
            seen.push(id);
        }
        body["registerIds"] = Value::Array(
            ids.iter()
                .map(|id| Value::String(id.clone()))
                .collect(),
        );
    }
    Ok(body)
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

    fn list_tables<'a>(&'a self) -> Fut<'a, Vec<SeatTable>> {
        Box::pin(async move {
            let reply = self.get_front("")?;
            let data = data_of(&reply.body)?;
            let mut register_names: Vec<(String, String)> = Vec::new();
            if let Some(rows) = data.get("registers").and_then(Value::as_array) {
                for row in rows {
                    let id = text_of(row, &["id"]);
                    if !id.is_empty() {
                        let name = text_of(row, &["name"]);
                        register_names
                            .push((id.clone(), if name.is_empty() { id } else { name }));
                    }
                }
            }
            let mut occupied: Vec<(String, String, String)> = Vec::new();
            for row in rows_of(data.get("sales"), "sales")? {
                let table_id = text_of(row, &["table_id", "tableId"]);
                let state = text_of(row, &["state", "status"]);
                if !table_id.is_empty() && matches!(state.as_str(), "open" | "held" | "payment_pending") {
                    occupied.push((
                        table_id,
                        text_of(row, &["id"]),
                        text_of(row, &["number"]),
                    ));
                }
            }
            let mut out = Vec::new();
            for row in rows_of(data.get("tables"), "tables")? {
                let id = text_of(row, &["id"]);
                let name = text_of(row, &["name"]);
                if id.is_empty() || name.is_empty() {
                    return Err(PosError::Unavailable("malformed table".to_owned()));
                }
                let register_id = text_of(row, &["register_id", "registerId"]);
                let register_name = register_names
                    .iter()
                    .find(|(found, _)| found == &register_id)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_default();
                let (occupied_sale, occupied_number) = occupied
                    .iter()
                    .find(|(table_id, _, _)| table_id == &id)
                    .map(|(_, sale, number)| (Some(sale.clone()), number.clone()))
                    .unwrap_or((None, String::new()));
                out.push(SeatTable {
                    id,
                    name,
                    register_id,
                    register_name,
                    seats: minor_of(row, &["seats"]),
                    occupied_sale,
                    occupied_number,
                });
            }
            Ok(out)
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

    fn create_sale_seated<'a>(
        &'a self,
        shift: &'a str,
        table: &'a str,
        guests: i64,
        currency: Option<&'a str>,
        nonce: &'a str,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            if shift.is_empty() || shift.chars().count() > 200 {
                return Err(PosError::Invalid("shift id is required".into()));
            }
            if table.is_empty() || table.chars().count() > 200 {
                return Err(PosError::Invalid("table id is required".into()));
            }
            if !(1..=100).contains(&guests) {
                return Err(PosError::Invalid(
                    "Choose between 1 and 100 guests.".into(),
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
                "tableId": table,
                "guests": guests,
                "serviceMode": "dine_in"
            });
            if let Some(code) = currency {
                body["currency"] = Value::String(code.to_owned());
            }
            let reply = self.post_cmd("sale.create", &body, nonce)?;
            seated_receipt(&reply.body, shift, table, guests, currency, nonce)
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

    fn cancel_sale<'a>(&'a self, sale: &'a str, version: i64) -> Fut<'a, ()> {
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
            let key = command_key("pos.sale.cancel", &[sale, &version_text]);
            let reply = self.post_cmd("sale.cancel", &body, &key)?;
            sale_receipt(&reply.body, sale, version)?;
            Ok(())
        })
    }

    fn set_sale_guests<'a>(&'a self, sale: &'a str, version: i64, guests: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            if !(1..=100).contains(&guests) {
                return Err(PosError::Invalid(
                    "Choose between 1 and 100 guests.".into(),
                ));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "guests": guests
            });
            let version_text = version.to_string();
            let guests_text = guests.to_string();
            let key = command_key("pos.sale.guests", &[sale, &version_text, &guests_text]);
            let reply = self.post_cmd("sale.guests", &body, &key)?;
            sale_receipt(&reply.body, sale, version)?;
            Ok(())
        })
    }

    fn move_sale_table<'a>(&'a self, sale: &'a str, version: i64, table: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if table.is_empty() {
                return Err(PosError::Invalid("table id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "tableId": table
            });
            let version_text = version.to_string();
            let key = command_key("pos.sale.move_table", &[sale, table, &version_text]);
            let reply = self.post_cmd("sale.move_table", &body, &key)?;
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
            refund_receipt(&reply.body, sale)?;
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

    fn get_day_report<'a>(
        &'a self,
        branch: &'a str,
        date: &'a str,
    ) -> Fut<'a, Option<DayReport>> {
        Box::pin(async move {
            day_inputs(branch, date)?;
            let suffix = format!("?branch={}&date={}", escape(branch), escape(date));
            let reply = match self.get_report(&suffix) {
                Ok(reply) => reply,
                Err(PosError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            day_report_of(&reply.body, branch, date, company.as_deref()).map(Some)
        })
    }

    fn list_day_closes<'a>(&'a self) -> Fut<'a, DayClosePage> {
        Box::pin(async move {
            let reply = self.post_closes()?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            closes_page_of(&reply.body, company.as_deref())
        })
    }

    fn prepare_day<'a>(&'a self, branch: &'a str, date: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            day_inputs(branch, date)?;
            let body = serde_json::json!({
                "branchId": branch,
                "businessDate": date
            });
            let key = command_key("pos.day.prepare", &[branch, date]);
            let reply = self.post_day("prepare", &body, &key)?;
            prepare_receipt(&reply.body)
        })
    }

    fn confirm_day<'a>(&'a self, id: &'a str, version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            if id.is_empty() || id.chars().count() > 200 {
                return Err(PosError::Invalid("day close id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("day close version is required".into()));
            }
            let body = serde_json::json!({
                "id": id,
                "expectedVersion": version
            });
            let version_text = version.to_string();
            let key = command_key("pos.day.confirm", &[id, &version_text]);
            let reply = self.post_day("confirm", &body, &key)?;
            confirm_receipt(&reply.body, id)?;
            Ok(())
        })
    }

    fn get_settings<'a>(&'a self) -> Fut<'a, SettingsPage> {
        Box::pin(async move {
            let reply = self.get_settings_reply()?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            settings_page_of(&reply.body, company.as_deref())
        })
    }

    fn save_register<'a>(
        &'a self,
        id: Option<&'a str>,
        warehouse: &'a str,
        name: &'a str,
        mode: &'a str,
        active: bool,
        version: i64,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            let edit_id = match id {
                Some(value) if value.is_empty() || value.chars().count() > 200 => {
                    return Err(PosError::Invalid("register id is required".into()));
                }
                Some(value) => Some(value),
                None => None,
            };
            if warehouse.is_empty() || warehouse.chars().count() > 200 {
                return Err(PosError::Invalid("warehouse id is required".into()));
            }
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 100 {
                return Err(PosError::Invalid("Review the sales point name.".into()));
            }
            if !matches!(mode, "retail" | "restaurant") {
                return Err(PosError::Invalid("Review the sales point mode.".into()));
            }
            if version < 0 || version == i64::MAX {
                return Err(PosError::Invalid("Review the sales point version.".into()));
            }
            if edit_id.is_none() && version != 0 {
                return Err(PosError::Invalid("Review the sales point version.".into()));
            }
            if edit_id.is_some() && version < 1 {
                return Err(PosError::Invalid("register version is required".into()));
            }
            let mut body = serde_json::json!({
                "warehouseId": warehouse,
                "name": name,
                "mode": mode,
                "active": active,
                "expectedVersion": version
            });
            if let Some(value) = edit_id {
                body["id"] = Value::String(value.to_owned());
            }
            let version_text = version.to_string();
            let active_text = active.to_string();
            let key = command_key(
                "pos.register.save",
                &[
                    edit_id.unwrap_or_default(),
                    warehouse,
                    name,
                    mode,
                    &active_text,
                    &version_text,
                ],
            );
            let reply = self.post_cmd("register.save", &body, &key)?;
            register_save_receipt(&reply.body, edit_id, version)
        })
    }

    fn save_catalog<'a>(&'a self, edit: &'a CatalogEdit) -> Fut<'a, ()> {
        Box::pin(async move {
            let body = catalog_edit_body(edit)?;
            let version_text = edit.expected_version.to_string();
            let tax_text = edit.tax_inclusive.to_string();
            let enabled_text = edit.enabled.to_string();
            let barcode = edit.barcode.trim();
            let registers = edit
                .register_ids
                .as_ref()
                .map(|ids| ids.join(","))
                .unwrap_or_default();
            let key = command_key(
                "pos.catalog.save",
                &[
                    &edit.product_id,
                    &version_text,
                    &edit.kind,
                    &edit.station,
                    &edit.category,
                    barcode,
                    &tax_text,
                    &enabled_text,
                    &edit.recipe_json,
                    &edit.modifiers_json,
                    &registers,
                ],
            );
            let reply = self.post_cmd("catalog.save", &body, &key)?;
            catalog_save_receipt(&reply.body, &edit.product_id, edit.expected_version)?;
            Ok(())
        })
    }

    fn create_table<'a>(
        &'a self,
        register: &'a str,
        name: &'a str,
        seats: i64,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            if register.is_empty() || register.chars().count() > 200 {
                return Err(PosError::Invalid("register id is required".into()));
            }
            let name = name.trim();
            if !(1..=40).contains(&name.chars().count()) {
                return Err(PosError::Invalid(
                    "Enter a table name between 1 and 40 characters.".into(),
                ));
            }
            if !(1..=100).contains(&seats) {
                return Err(PosError::Invalid("Enter between 1 and 100 seats.".into()));
            }
            let body = serde_json::json!({
                "registerId": register,
                "name": name,
                "seats": seats
            });
            let seats_text = seats.to_string();
            let key = command_key("pos.table.create", &[register, name, &seats_text]);
            let reply = self.post_cmd("table.create", &body, &key)?;
            table_receipt(&reply.body)
        })
    }

    fn get_ops<'a>(&'a self) -> Fut<'a, OpsPage> {
        Box::pin(async move {
            let reply = self.get_backoffice("?tab=settings")?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            ops_page_of(&reply.body, company.as_deref())
        })
    }

    fn save_ops<'a>(&'a self, enabled: bool, discount_bps: i64, version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            ops_version(version)?;
            if !(0..=10000).contains(&discount_bps) {
                return Err(PosError::Invalid(
                    "Review the cashier discount limit.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": version,
                "enabled": enabled,
                "cashierDiscountBps": discount_bps
            });
            let enabled_text = enabled.to_string();
            let bps_text = discount_bps.to_string();
            let version_text = version.to_string();
            let key = command_key(
                "pos.settings.operations",
                &[&enabled_text, &bps_text, &version_text],
            );
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let reply = self.post_cmd("settings.operations", &body, &key)?;
            ops_receipt(&reply.body, company.as_deref(), version)
        })
    }

    fn save_schedules<'a>(&'a self, profiles_json: &'a str, version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            ops_version(version)?;
            let text = profiles_json.trim();
            let profiles = schedules_value(text).ok_or_else(|| {
                PosError::Invalid("Review the menu hours and weekdays.".to_owned())
            })?;
            let body = serde_json::json!({
                "expectedVersion": version,
                "profiles": profiles
            });
            let version_text = version.to_string();
            let key = command_key("pos.settings.schedules", &[text, &version_text]);
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let reply = self.post_cmd("settings.schedules", &body, &key)?;
            ops_receipt(&reply.body, company.as_deref(), version)
        })
    }

    fn save_policy<'a>(&'a self, policy: &'a ServicePolicy, version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            ops_version(version)?;
            let policy_value = policy_body(policy)?;
            let body = serde_json::json!({
                "expectedVersion": version,
                "policy": policy_value
            });
            let enabled_text = policy.enabled.to_string();
            let rate_text = policy.rate_bps.to_string();
            let guests_text = policy.minimum_guests.to_string();
            let dine_text = policy.dine_in_only.to_string();
            let tax_text = policy.tax_bps.to_string();
            let inclusive_text = policy.tax_inclusive.to_string();
            let account = policy.revenue_account_id.as_deref().unwrap_or_default();
            let subs_text = policy.substitutions_enabled.to_string();
            let sub_price_text = policy.substitution_price_minor.to_string();
            let provenance = policy.provenance.trim();
            let version_text = version.to_string();
            let key = command_key(
                "pos.settings.service_policy",
                &[
                    &enabled_text,
                    &rate_text,
                    &guests_text,
                    &policy.base,
                    &policy.rounding,
                    &dine_text,
                    &tax_text,
                    &inclusive_text,
                    account,
                    &subs_text,
                    &sub_price_text,
                    provenance,
                    &version_text,
                ],
            );
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let reply = self.post_cmd("settings.service_policy", &body, &key)?;
            policy_receipt(&reply.body, company.as_deref(), version)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn status_409_maps_to_conflict() {
        let body = r#"{"error":{"code":"POS_VERSION_CONFLICT","message":"Reload this ticket."}}"#;
        assert_eq!(
            map_status(409, body),
            PosError::Conflict("Reload this ticket.".to_owned())
        );
        assert_eq!(
            map_status(409, "{}"),
            PosError::Conflict("http 409".to_owned())
        );
    }

    #[test]
    fn other_statuses_keep_their_mapping() {
        assert_eq!(map_status(401, "{}"), PosError::Unauthorized);
        assert_eq!(map_status(403, "{}"), PosError::Forbidden);
        assert_eq!(map_status(404, "{}"), PosError::NotFound);
        assert_eq!(
            map_status(422, r#"{"error":{"message":"bad fields"}}"#),
            PosError::Invalid("bad fields".to_owned())
        );
        assert_eq!(
            map_status(503, r#"{"error":{"message":"down"}}"#),
            PosError::Unavailable("down".to_owned())
        );
    }

    #[test]
    fn sale_money_requires_present_total() {
        let missing = json!({"id": "sale-1", "state": "open", "currency": "THB"});
        assert!(sale_of(&missing).is_none());
        let null_total = json!({"id": "sale-1", "state": "open", "total_minor": null});
        assert!(sale_of(&null_total).is_none());
        let snake = json!({"id": "sale-1", "state": "open", "total_minor": 12345});
        assert_eq!(sale_of(&snake).map(|sale| sale.total_minor), Some(12345));
        let camel = json!({"id": "sale-1", "state": "open", "totalMinor": 500});
        assert_eq!(sale_of(&camel).map(|sale| sale.total_minor), Some(500));
    }

    #[test]
    fn line_money_requires_present_values() {
        let full = json!({
            "id": "line-1", "quantity_milli": 2000, "returned_milli": 0,
            "price_minor": 5000, "discount_minor": 250, "subtotal_minor": 9500
        });
        let line = line_of(&full).expect("complete line parses");
        assert_eq!(line.subtotal_minor, 9500);
        assert_eq!(line.discount_minor, 250);
        for key in [
            "quantity_milli",
            "returned_milli",
            "price_minor",
            "discount_minor",
            "subtotal_minor",
        ] {
            let mut partial = full.clone();
            partial.as_object_mut().expect("row object").remove(key);
            assert!(line_of(&partial).is_none(), "missing {key} must fail");
        }
    }

    #[test]
    fn pay_money_requires_present_amount_and_refunded() {
        let full = json!({
            "state": "succeeded", "method": "cash",
            "amount_minor": 10000, "refunded_minor": 2500
        });
        let pay = pay_of(&full).expect("complete payment parses");
        assert_eq!(pay.refunded_minor, 2500);
        let no_refunded = json!({
            "state": "succeeded", "method": "cash", "amount_minor": 10000
        });
        assert!(pay_of(&no_refunded).is_none());
        let no_amount = json!({
            "state": "succeeded", "method": "cash", "refunded_minor": 0
        });
        assert!(pay_of(&no_amount).is_none());
    }

    #[test]
    fn refund_and_shift_money_require_present_values() {
        let refund = json!({
            "id": "r-1", "sale_id": "sale-1", "state": "requested",
            "amount_minor": 1000, "version": 1
        });
        let parsed = refund_of(&refund).expect("complete refund parses");
        assert_eq!(parsed.amount_minor, 1000);
        let mut no_amount = refund.clone();
        no_amount.as_object_mut().expect("row object").remove("amount_minor");
        assert!(refund_of(&no_amount).is_none());
        let shift = json!({"id": "sh-1", "state": "open", "opening_minor": 10000});
        assert_eq!(
            shift_of(&shift).map(|found| found.opening_minor),
            Some(10000)
        );
        let no_opening = json!({"id": "sh-1", "state": "open"});
        assert!(shift_of(&no_opening).is_none());
    }

    #[test]
    fn refund_receipt_binds_echoed_sale_and_state() {
        let ok = r#"{"data":{"id":"r-1","saleId":"sale-1","state":"requested"},"context":{}}"#;
        assert!(refund_receipt(ok, "sale-1").is_ok());
        let id_only = r#"{"data":{"id":"r-1"},"context":{}}"#;
        assert!(refund_receipt(id_only, "sale-1").is_ok());
        let wrong_sale = r#"{"data":{"id":"r-1","saleId":"sale-2","state":"requested"},"context":{}}"#;
        assert_eq!(
            refund_receipt(wrong_sale, "sale-1"),
            Err(PosError::Unavailable("refund receipt mismatch".to_owned()))
        );
        let snake_wrong_sale =
            r#"{"data":{"id":"r-1","sale_id":"sale-2"},"context":{}}"#;
        assert!(refund_receipt(snake_wrong_sale, "sale-1").is_err());
        let wrong_state = r#"{"data":{"id":"r-1","saleId":"sale-1","state":"approved"},"context":{}}"#;
        assert_eq!(
            refund_receipt(wrong_state, "sale-1"),
            Err(PosError::Unavailable("refund receipt mismatch".to_owned()))
        );
        let empty_id = r#"{"data":{"saleId":"sale-1"},"context":{}}"#;
        assert!(refund_receipt(empty_id, "sale-1").is_err());
    }

    #[test]
    fn reject_receipt_does_not_demand_version() {
        let no_version = r#"{"data":{"id":"r-1"},"context":{}}"#;
        assert!(refund_reject_receipt(no_version, "r-1").is_ok());
        let with_version = r#"{"data":{"id":"r-1","version":2},"context":{}}"#;
        assert!(refund_reject_receipt(with_version, "r-1").is_ok());
        let wrong_id = r#"{"data":{"id":"r-2"},"context":{}}"#;
        assert!(refund_reject_receipt(wrong_id, "r-1").is_err());
    }

    #[test]
    fn approve_receipt_still_demands_next_version() {
        let ok = r#"{"data":{"id":"r-1","version":2},"context":{}}"#;
        assert!(refund_approve_receipt(ok, "r-1", 1).is_ok());
        let no_version = r#"{"data":{"id":"r-1"},"context":{}}"#;
        assert!(refund_approve_receipt(no_version, "r-1", 1).is_err());
    }

    use erpx_client::{Transport, TransportResponse};

    struct SeatRec {
        calls: std::sync::Mutex<Vec<(String, String, Vec<(String, String)>)>>,
        get_body: String,
        post_body: String,
    }

    impl SeatRec {
        fn new(get_body: &str, post_body: &str) -> Self {
            Self {
                calls: std::sync::Mutex::new(Vec::new()),
                get_body: get_body.to_owned(),
                post_body: post_body.to_owned(),
            }
        }

        fn posts(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.calls
                .lock()
                .expect("calls lock")
                .iter()
                .filter(|(method, _, _)| method == "POST")
                .cloned()
                .collect()
        }
    }

    impl Transport for SeatRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: self.get_body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push((
                "POST".to_owned(),
                format!("{url} {body}"),
                headers.to_vec(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: self.post_body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch not used".to_owned())
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        use std::sync::Arc;
        use std::task::{Context, Poll, Wake, Waker};
        struct Nop;
        impl Wake for Nop {
            fn wake(self: Arc<Self>) {}
        }
        let waker = Waker::from(Arc::new(Nop));
        let mut context = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn seat_port(get_body: &str, post_body: &str) -> HttpPosPort<SeatRec> {
        HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            SeatRec::new(get_body, post_body),
        )
    }

    #[test]
    fn http_set_sale_guests_wire_and_receipt() {
        let port = seat_port("", r#"{"data":{"id":"sale-1","version":4}}"#);
        assert_eq!(run(port.set_sale_guests("sale-1", 3, 4)), Ok(()));
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/sale.guests "));
        let body: serde_json::Value = serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
            .expect("json body");
        assert_eq!(body, json!({"id": "sale-1", "expectedVersion": 3, "guests": 4}));
        assert!(posts[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && !value.is_empty()));
        let refused = seat_port("", "{}");
        assert!(matches!(
            run(refused.set_sale_guests("sale-1", 3, 0)),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.posts().is_empty());
    }

    #[test]
    fn http_move_sale_table_wire_and_receipt() {
        let port = seat_port("", r#"{"data":{"id":"sale-1","version":4}}"#);
        assert_eq!(run(port.move_sale_table("sale-1", 3, "table-1")), Ok(()));
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/sale.move_table "));
        let body: serde_json::Value = serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
            .expect("json body");
        assert_eq!(
            body,
            json!({"id": "sale-1", "expectedVersion": 3, "tableId": "table-1"})
        );
        let mismatched = seat_port("", r#"{"data":{"id":"sale-1","version":99}}"#);
        assert!(matches!(
            run(mismatched.move_sale_table("sale-1", 3, "table-1")),
            Err(PosError::Unavailable(_))
        ));
    }

    #[test]
    fn http_create_sale_seated_wire_and_receipt() {
        let reply = r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","version":1,"state":"open","tableId":"table-1"}}"#;
        let port = seat_port("", reply);
        assert_eq!(
            run(port.create_sale_seated("shift-1", "table-1", 2, Some("THB"), "nonce-abc")),
            Ok("11111111-1111-1111-1111-111111111111".to_owned())
        );
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/sale.create "));
        let body: serde_json::Value = serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
            .expect("json body");
        assert_eq!(
            body,
            json!({"shiftId": "shift-1", "tableId": "table-1", "guests": 2, "serviceMode": "dine_in", "currency": "THB"})
        );
        assert!(posts[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "nonce-abc"));
        let wrong_table = seat_port(
            "",
            r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","version":1,"state":"open","tableId":"table-9"}}"#,
        );
        assert!(matches!(
            run(wrong_table.create_sale_seated("shift-1", "table-1", 2, None, "nonce-abc")),
            Err(PosError::Unavailable(_))
        ));
        let refused = seat_port("", "{}");
        assert!(matches!(
            run(refused.create_sale_seated("shift-1", "table-1", 0, None, "nonce-abc")),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.posts().is_empty());
    }

    #[test]
    fn http_list_tables_parses_floor_and_occupancy() {
        let body = r#"{"data":{"registers":[{"id":"reg-1","name":"Bar","mode":"restaurant","active":true}],"tables":[{"id":"t-1","name":"T01","register_id":"reg-1","seats":4},{"id":"t-2","name":"T02","register_id":"reg-1","seats":2}],"sales":[{"id":"sale-9","number":"POS-9","table_id":"t-2","state":"open"},{"id":"sale-77","number":"POS-77","table_id":"t-1","state":"completed"}]}}"#;
        let port = seat_port(body, "{}");
        let tables = run(port.list_tables()).expect("tables parse");
        assert_eq!(tables.len(), 2);
        assert_eq!(tables[0].id, "t-1");
        assert_eq!(tables[0].register_name, "Bar");
        assert_eq!(tables[0].seats, 4);
        assert_eq!(tables[0].occupied_sale, None);
        assert_eq!(tables[1].occupied_sale.as_deref(), Some("sale-9"));
        assert_eq!(tables[1].occupied_number, "POS-9");
        let malformed = seat_port(r#"{"data":{"registers":[],"tables":[{}],"sales":[]}}"#, "{}");
        assert!(matches!(
            run(malformed.list_tables()),
            Err(PosError::Unavailable(_))
        ));
    }
}

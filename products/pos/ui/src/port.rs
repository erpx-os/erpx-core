use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
use erpx_client::wire::{command_key, error_message, escape, public_headers, valid_command_key};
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
    pub cash_expected_minor: Option<i64>,
    pub tender_totals: Vec<ShiftTender>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShiftTender {
    pub method: String,
    pub received_minor: i64,
    pub returned_minor: i64,
}

pub const SHIFT_DENOMINATIONS: [i64; 11] = [
    100_000, 50_000, 10_000, 5_000, 2_000, 1_000, 500, 200, 100, 50, 25,
];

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
    pub note: String,
    pub modifiers: Vec<LineModifier>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineModifier {
    pub id: String,
    pub name: String,
    pub price_minor: i64,
    pub quantity: i64,
    pub group_id: Option<String>,
    pub group_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModifierSelection {
    pub group_id: Option<String>,
    pub choice_id: String,
    pub quantity: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pay {
    pub state: String,
    pub method: String,
    pub amount_minor: i64,
    pub refunded_minor: i64,
    pub id: String,
    pub version: i64,
    pub payer_email: String,
    pub checkout_url: String,
    pub qr_data: String,
    pub provider_confirmed: bool,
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
    pub can_read: bool,
    pub can_approve: bool,
    pub room_charge_enabled: bool,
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
    pub can_accounting: bool,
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
pub struct SettingsSave {
    pub enabled: bool,
    pub currency: String,
    pub timezone: String,
    pub cashier_discount_bps: i64,
    pub accounts: Vec<(String, String)>,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootstrapSetup {
    pub register_id: Option<String>,
    pub warehouse_id: Option<String>,
    pub bank_account_id: Option<String>,
    pub mode: String,
    pub register_name: Option<String>,
}

pub const SETTINGS_ACCOUNT_KEYS: [&str; 18] = [
    "chartId",
    "cash",
    "bank",
    "edc",
    "stripe",
    "receivable",
    "revenue",
    "outputTax",
    "inventory",
    "cogs",
    "advance",
    "wip",
    "waste",
    "refund",
    "fees",
    "cashDifference",
    "cashTransfer",
    "disputes",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupRate {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupPrereq {
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub context_key: Option<String>,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
    pub unsupported_existing_mapping: bool,
    pub unavailable_reason: String,
    pub charts: Vec<StartupChart>,
    pub accounts: Vec<StartupAccount>,
    pub periods: Vec<StartupPeriod>,
    pub rates: Vec<StartupRate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupMapping {
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub version: Option<i64>,
    pub can_configure: bool,
    pub context_key: Option<String>,
    pub configuration: Option<Vec<(String, String)>>,
    pub charts: Vec<StartupChart>,
    pub accounts: Vec<StartupAccount>,
    pub expected_sales_defaults: Option<(String, i64)>,
    pub requires_approved_defaults: bool,
    pub unsupported_existing_mapping: bool,
    pub unavailable_reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupWarehouse {
    pub id: String,
    pub branch_id: String,
    pub code: String,
    pub name: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupProduct {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub item_type: String,
    pub tracking_mode: String,
    pub unit: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupWorkspace {
    pub company_id: String,
    pub available: bool,
    pub context_key: Option<String>,
    pub document_currency: Option<String>,
    pub can_create_warehouse: bool,
    pub can_create_product: bool,
    pub can_prepare_initial_stock: bool,
    pub can_bootstrap: bool,
    pub can_configure_catalogue: bool,
    pub can_approve_accounting: bool,
    pub accounting_prepared: bool,
    pub accounting_approved: bool,
    pub unavailable_reason: String,
    pub bank_accounts: Vec<(String, String)>,
    pub branches: Vec<(String, String)>,
    pub warehouses: Vec<StartupWarehouse>,
    pub products: Vec<StartupProduct>,
    pub registers: Vec<(String, String, bool, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupPage {
    pub prerequisites: StartupPrereq,
    pub mapping: StartupMapping,
    pub workspace: StartupWorkspace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductEntryChoice {
    pub product_id: String,
    pub href: String,
    pub holding_slug: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductEntryHolding {
    pub holding_slug: String,
    pub origin: String,
}

fn entry_slug_ok(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
}

fn entry_origin(value: &str) -> Option<String> {
    let rest = value.get(8..).filter(|_| {
        value
            .get(..8)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    })?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let pathname = rest.get(authority.len()..).unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || rest.contains('?')
        || rest.contains('#')
        || !matches!(pathname, "" | "/")
    {
        return None;
    }
    Some(format!("https://{authority}"))
}

pub fn direct_product_entry_href(
    host: &str,
    choices: &[ProductEntryChoice],
    holding: Option<&ProductEntryHolding>,
) -> Option<String> {
    if host.is_empty()
        || matches!(
            host,
            "apps" | "admin" | "account" | "booking" | "portal" | "legal-portal" | "forms"
        )
    {
        return None;
    }
    let [choice] = choices else {
        return None;
    };
    if choice.product_id != host || !entry_slug_ok(&choice.holding_slug) {
        return None;
    }
    let expected_origin = match holding {
        Some(holding) => {
            if !entry_slug_ok(&holding.holding_slug)
                || holding.holding_slug != choice.holding_slug
            {
                return None;
            }
            Some(entry_origin(&holding.origin)?)
        }
        None => None,
    };
    let href = &choice.href;
    if href.is_empty()
        || href.chars().count() > 4096
        || href.starts_with("//")
        || href
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '\\' || ch.is_control() || ch == '\u{7f}')
    {
        return None;
    }
    if let Some(path) = href.strip_prefix('/') {
        let path = path.split(['?', '#']).next().unwrap_or_default();
        if path.is_empty() {
            return None;
        }
        return Some(href.clone());
    }
    if let Some(rest) = href.get(8..).filter(|_| {
        href.get(..8)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    }) {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if authority.is_empty() || authority.contains('@') {
            return None;
        }
        if let Some(expected) = &expected_origin {
            if !format!("https://{authority}").eq_ignore_ascii_case(expected) {
                return None;
            }
        }
        return Some(href.clone());
    }
    let head = href.split(['/', '?', '#']).next().unwrap_or_default();
    if head.contains(':') || expected_origin.is_some() || head.is_empty() {
        return None;
    }
    Some(href.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialWarehouse {
    pub id: String,
    pub name: String,
    pub branch_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialProduct {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialLot {
    pub lot_code: String,
    pub serial_number: String,
    pub counted_quantity: String,
    pub unit_cost: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialRecord {
    pub id: String,
    pub number: String,
    pub status: String,
    pub version: i64,
    pub count_date: String,
    pub reason: String,
    pub warehouse_name: String,
    pub sku: String,
    pub product_name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub counted_quantity: String,
    pub counted_value: String,
    pub unit_cost: String,
    pub journal_id: String,
    pub can_submit: bool,
    pub can_approve: bool,
    pub can_post: bool,
    pub can_reject: bool,
    pub can_cancel: bool,
    pub lots: Vec<InitialLot>,
    pub decisions: Vec<(String, String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialPage {
    pub company_id: String,
    pub available: bool,
    pub currency: String,
    pub context_key: Option<String>,
    pub unavailable_reason: String,
    pub can_prepare: bool,
    pub sel_warehouse: String,
    pub sel_product: String,
    pub sel_date: String,
    pub readiness_posting: bool,
    pub readiness_variance: bool,
    pub readiness_period: bool,
    pub warehouses: Vec<InitialWarehouse>,
    pub branches: Vec<(String, String)>,
    pub products: Vec<InitialProduct>,
    pub record: Option<InitialRecord>,
}

pub const CASHIER_RECORD_KINDS: [&str; 5] = [
    "pos_sale",
    "pos_shift",
    "pos_receipt",
    "pos_day_report",
    "pos_initial_stock",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CashierRecordTarget {
    Sale,
    Shift,
    Receipt,
    DayReport,
    InitialStock,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CashierRecord {
    Sale(Ticket),
    Shift(Shift),
    Receipt(ReceiptSnapshot),
    DayReport(DayClose, Option<DayReport>),
    InitialStock(InitialPage),
}

pub fn cashier_record_target(
    app: &str,
    kind: &str,
    section: &str,
) -> Result<CashierRecordTarget, PosError> {
    if app != "pos" || !(section.is_empty() || section == "overview") {
        return Err(PosError::NotFound);
    }
    match kind {
        "pos_sale" => Ok(CashierRecordTarget::Sale),
        "pos_shift" => Ok(CashierRecordTarget::Shift),
        "pos_receipt" => Ok(CashierRecordTarget::Receipt),
        "pos_day_report" => Ok(CashierRecordTarget::DayReport),
        "pos_initial_stock" => Ok(CashierRecordTarget::InitialStock),
        _ => Err(PosError::NotFound),
    }
}

pub fn can_cashier_record(permissions: &[String]) -> bool {
    permissions
        .iter()
        .any(|permission| permission == "pos.sell" || permission == "pos.read")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HousekeepingRecordTarget {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HousekeepingRecord {}

pub fn housekeeping_record_target(
    app: &str,
    branch: &str,
    department: &str,
    _kind: &str,
    section: &str,
) -> Result<HousekeepingRecordTarget, PosError> {
    if app != "pos" || branch.is_empty() || department.is_empty() || section != "overview" {
        return Err(PosError::NotFound);
    }
    Err(PosError::NotFound)
}

pub const FRONT_DESK_RECORD_KINDS: [&str; 5] = [
    "pos_sale",
    "pos_shift",
    "pos_receipt",
    "pos_day_report",
    "pos_initial_stock",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontDeskRecordTarget {
    Sale,
    Shift,
    Receipt,
    DayReport,
    InitialStock,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrontDeskRecord {
    Sale(Ticket),
    Shift(Shift),
    Receipt(ReceiptSnapshot),
    DayReport(DayClose, Option<DayReport>),
    InitialStock(InitialPage),
}

pub fn front_desk_record_target(
    app: &str,
    kind: &str,
    section: &str,
) -> Result<FrontDeskRecordTarget, PosError> {
    if app != "pos" || !(section.is_empty() || section == "overview") {
        return Err(PosError::NotFound);
    }
    match kind {
        "pos_sale" => Ok(FrontDeskRecordTarget::Sale),
        "pos_shift" => Ok(FrontDeskRecordTarget::Shift),
        "pos_receipt" => Ok(FrontDeskRecordTarget::Receipt),
        "pos_day_report" => Ok(FrontDeskRecordTarget::DayReport),
        "pos_initial_stock" => Ok(FrontDeskRecordTarget::InitialStock),
        _ => Err(PosError::NotFound),
    }
}

pub fn can_front_desk_record(permissions: &[String]) -> bool {
    permissions
        .iter()
        .any(|permission| permission == "pos.sell" || permission == "pos.read")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomsRecordTarget {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomsRecord {}

pub fn rooms_record_target(
    app: &str,
    branch: &str,
    department: &str,
    _kind: &str,
    section: &str,
) -> Result<RoomsRecordTarget, PosError> {
    if app != "pos" || branch.is_empty() || department.is_empty() || section != "overview" {
        return Err(PosError::NotFound);
    }
    Err(PosError::NotFound)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchRoomsRecordTarget {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchRoomsRecord {}

pub fn branch_rooms_record_target(
    app: &str,
    branch: &str,
    _kind: &str,
    section: &str,
) -> Result<BranchRoomsRecordTarget, PosError> {
    if app != "pos" || branch.is_empty() || section != "overview" {
        return Err(PosError::NotFound);
    }
    Err(PosError::NotFound)
}

pub fn can_branch_rooms_record(permissions: &[String]) -> bool {
    permissions
        .iter()
        .any(|permission| permission == "pos.sell" || permission == "pos.read")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NightAuditRecordTarget {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NightAuditRecord {}

pub fn night_audit_record_target(
    app: &str,
    branch: &str,
    department: &str,
    _kind: &str,
    section: &str,
) -> Result<NightAuditRecordTarget, PosError> {
    if app != "pos" || branch.is_empty() || department.is_empty() || section != "overview" {
        return Err(PosError::NotFound);
    }
    Err(PosError::NotFound)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodayRecordTarget {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TodayRecord {}

pub fn today_record_target(
    app: &str,
    branch: &str,
    _kind: &str,
    section: &str,
) -> Result<TodayRecordTarget, PosError> {
    if app != "pos" || branch.is_empty() || section != "overview" {
        return Err(PosError::NotFound);
    }
    Err(PosError::NotFound)
}

pub fn can_today_record(permissions: &[String]) -> bool {
    permissions
        .iter()
        .any(|permission| permission == "pos.sell" || permission == "pos.read")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldingsRecordTarget {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HoldingsRecord {}

pub fn holdings_record_target(
    app: &str,
    holding: &str,
    _kind: &str,
    section: &str,
) -> Result<HoldingsRecordTarget, PosError> {
    if app != "pos" || !entry_slug_ok(holding) || section != "overview" {
        return Err(PosError::NotFound);
    }
    Err(PosError::NotFound)
}

pub fn can_holdings_record(permissions: &[String]) -> bool {
    permissions
        .iter()
        .any(|permission| permission == "pos.sell" || permission == "pos.read")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldingReservationsRecordTarget {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HoldingReservationsRecord {}

pub fn holding_reservations_record_target(
    app: &str,
    holding: &str,
    _kind: &str,
    section: &str,
) -> Result<HoldingReservationsRecordTarget, PosError> {
    if app != "pos" || !entry_slug_ok(holding) || section != "overview" {
        return Err(PosError::NotFound);
    }
    Err(PosError::NotFound)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldingNightAuditRecordTarget {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HoldingNightAuditRecord {}

pub fn holding_night_audit_record_target(
    app: &str,
    holding: &str,
    _kind: &str,
    section: &str,
) -> Result<HoldingNightAuditRecordTarget, PosError> {
    if app != "pos" || !entry_slug_ok(holding) || section != "overview" {
        return Err(PosError::NotFound);
    }
    Err(PosError::NotFound)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldingTodayRecordTarget {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HoldingTodayRecord {}

pub fn holding_today_record_target(
    app: &str,
    holding: &str,
    _kind: &str,
    section: &str,
) -> Result<HoldingTodayRecordTarget, PosError> {
    if app != "pos" || !entry_slug_ok(holding) || section != "overview" {
        return Err(PosError::NotFound);
    }
    Err(PosError::NotFound)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomChargeReview {
    pub id: String,
    pub number: String,
    pub state: String,
    pub stage: String,
    pub version: i64,
    pub sale_id: String,
    pub property_id: String,
    pub branch_id: String,
    pub amount_minor: i64,
    pub reason: String,
    pub requested_by: String,
    pub can_act: bool,
    pub can_approve: bool,
    pub source_current: bool,
    pub reason_disabled: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomChargeSubmit {
    pub command_id: String,
    pub pair_id: String,
    pub amount_minor: i64,
    pub property_id: String,
    pub stay_id: String,
    pub account_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairCommandStatus {
    NotYetSent,
    AwaitingOutcome,
    Denied,
    Partial,
    Confirmed,
    Conflicted,
}

impl PairCommandStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotYetSent => "not_yet_sent",
            Self::AwaitingOutcome => "awaiting_outcome",
            Self::Denied => "denied",
            Self::Partial => "partial",
            Self::Confirmed => "confirmed",
            Self::Conflicted => "conflicted",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "not_yet_sent" => Some(Self::NotYetSent),
            "awaiting_outcome" => Some(Self::AwaitingOutcome),
            "denied" => Some(Self::Denied),
            "partial" => Some(Self::Partial),
            "confirmed" => Some(Self::Confirmed),
            "conflicted" => Some(Self::Conflicted),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairReceiptOutcome {
    Confirmed,
    Denied,
    Partial,
    Conflicted,
}

impl PairReceiptOutcome {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "confirmed" => Some(Self::Confirmed),
            "denied" => Some(Self::Denied),
            "partial" => Some(Self::Partial),
            "conflicted" => Some(Self::Conflicted),
            _ => None,
        }
    }

    pub fn status(&self) -> PairCommandStatus {
        match self {
            Self::Confirmed => PairCommandStatus::Confirmed,
            Self::Denied => PairCommandStatus::Denied,
            Self::Partial => PairCommandStatus::Partial,
            Self::Conflicted => PairCommandStatus::Conflicted,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairSyncOutcome {
    Synced,
    Skipped,
    Failed,
    NotAttempted,
}

impl PairSyncOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Synced => "synced",
            Self::Skipped => "skipped",
            Self::Failed => "failed",
            Self::NotAttempted => "not_attempted",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "synced" => Some(Self::Synced),
            "skipped" => Some(Self::Skipped),
            "failed" => Some(Self::Failed),
            "not_attempted" => Some(Self::NotAttempted),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairInboxSync {
    pub outcome: PairSyncOutcome,
    pub code: String,
    pub case_opened: bool,
    pub command_id: String,
}

impl PairInboxSync {
    pub fn synced(command_id: &str, case_opened: bool) -> Self {
        Self {
            outcome: PairSyncOutcome::Synced,
            code: "PAIR_INBOX_SYNCED".to_owned(),
            case_opened,
            command_id: command_id.to_owned(),
        }
    }

    pub fn not_attempted(command_id: &str) -> Self {
        Self {
            outcome: PairSyncOutcome::NotAttempted,
            code: "PAIR_INBOX_SYNC_NOT_ATTEMPTED".to_owned(),
            case_opened: false,
            command_id: command_id.to_owned(),
        }
    }

    pub fn is_synced(&self) -> bool {
        self.outcome == PairSyncOutcome::Synced
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomChargeReceipt {
    pub command_id: String,
    pub pair_id: String,
    pub package_id: String,
    pub kind: String,
    pub payload_hash: String,
    pub outcome: PairReceiptOutcome,
    pub reason: Option<String>,
    pub recorded_at: i64,
    pub checked_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomChargeSubmitReply {
    pub command_id: String,
    pub status: PairCommandStatus,
    pub payload_hash: String,
    pub held: Option<String>,
    pub inbox_sync: PairInboxSync,
    pub receipt: Option<RoomChargeReceipt>,
}

impl RoomChargeSubmitReply {
    pub fn terminal(&self) -> bool {
        matches!(
            self.status,
            PairCommandStatus::Denied
                | PairCommandStatus::Partial
                | PairCommandStatus::Confirmed
                | PairCommandStatus::Conflicted
        )
    }

    pub fn fully_confirmed(&self) -> bool {
        self.status == PairCommandStatus::Confirmed
            && self.held.is_none()
            && self.inbox_sync.is_synced()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairStatusReceipt {
    pub outcome: PairReceiptOutcome,
    pub reason: Option<String>,
    pub recorded_at: i64,
    pub checked_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairStatus {
    pub command_id: String,
    pub pair_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub holding_id: String,
    pub user_id: String,
    pub status: PairCommandStatus,
    pub payload_hash: String,
    pub checked_at: i64,
    pub held: Option<String>,
    pub inbox_sync: PairInboxSync,
    pub receipt: Option<PairStatusReceipt>,
}

impl PairStatus {
    pub fn terminal(&self) -> bool {
        matches!(
            self.status,
            PairCommandStatus::Denied
                | PairCommandStatus::Partial
                | PairCommandStatus::Confirmed
                | PairCommandStatus::Conflicted
        )
    }

    pub fn fully_confirmed(&self) -> bool {
        self.status == PairCommandStatus::Confirmed
            && self.held.is_none()
            && self.inbox_sync.is_synced()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowPerson {
    pub user_id: String,
    pub name: String,
    pub team_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowStep {
    pub key: String,
    pub action: String,
    pub status: String,
    pub primary_name: String,
    pub blocker: String,
    pub candidates: Vec<FlowPerson>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowView {
    pub record_id: String,
    pub record_version: i64,
    pub version: i64,
    pub state: String,
    pub can_manage: bool,
    pub steps: Vec<FlowStep>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptLine {
    pub id: String,
    pub name: String,
    pub quantity_milli: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub modifiers_json: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptPay {
    pub method: String,
    pub amount_minor: i64,
    pub tendered_minor: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptSnapshot {
    pub sale_id: String,
    pub number: String,
    pub currency: String,
    pub business_date: String,
    pub company_name: String,
    pub register_name: String,
    pub customer_name: String,
    pub customer_phone: String,
    pub customer_email: String,
    pub customer_address: String,
    pub lines: Vec<ReceiptLine>,
    pub payments: Vec<ReceiptPay>,
    pub discount_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
    pub room_charge: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTransfer {
    pub id: String,
    pub reference: String,
    pub amount_minor: i64,
    pub sale_id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankEvidence {
    pub id: String,
    pub transaction_date: String,
    pub external_id: String,
    pub amount_minor: i64,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingPage {
    pub items: Vec<PendingTransfer>,
    pub evidence: Vec<BankEvidence>,
    pub can_verify: bool,
    pub can_cancel: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageNotice {
    pub new_work: bool,
    pub settle_existing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderConnection {
    pub account_id: String,
    pub livemode: bool,
    pub state: String,
    pub version: i64,
    pub charges_enabled: bool,
    pub payouts_enabled: bool,
    pub card_enabled: bool,
    pub promptpay_enabled: bool,
    pub onboarding_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderJob {
    pub id: String,
    pub kind: String,
    pub record_id: String,
    pub state: String,
    pub last_error: String,
    pub refund_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderConnectionPage {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub connection: Option<ProviderConnection>,
    pub jobs: Vec<ProviderJob>,
    pub can_configure_provider: bool,
    pub can_finance_approve: bool,
    pub can_approve: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettlementRow {
    pub id: String,
    pub kind: String,
    pub provider_id: String,
    pub amount_minor: i64,
    pub fee_minor: i64,
    pub currency: String,
    pub state: String,
    pub journal_id: Option<String>,
    pub bank_transaction_id: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankTxn {
    pub id: String,
    pub transaction_date: String,
    pub description: String,
    pub amount_minor: i64,
    pub currency: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettlementPage {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub connection_version: Option<i64>,
    pub settlements: Vec<SettlementRow>,
    pub bank_rows: Vec<BankTxn>,
    pub can_finance_approve: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerHit {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerCreate {
    pub name: String,
    pub phone: String,
    pub email: String,
    pub address: Option<CustomerAddress>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerAddress {
    pub line1: String,
    pub city: String,
    pub postal_code: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushPreferences {
    pub enabled: bool,
    pub work_enabled: bool,
    pub mention_enabled: bool,
    pub system_enabled: bool,
    pub calendar_enabled: bool,
    pub notice_enabled: bool,
    pub quiet_start_minute: Option<i64>,
    pub quiet_end_minute: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushSettings {
    pub available: bool,
    pub public_key: Option<String>,
    pub preferences: Option<PushPreferences>,
    pub device_count: i64,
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

fn encoded_path_bad(path: &str) -> bool {
    let bytes = path.as_bytes();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if bytes[index] == b'%' {
            if let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3]) {
                if let Ok(byte) = u8::from_str_radix(hex, 16) {
                    if byte == 0x2f || byte == 0x5c || byte <= 0x1f {
                        return true;
                    }
                }
            }
        }
        index += 1;
    }
    false
}

fn dot_kind(segment: &str) -> u8 {
    let lowered = segment.replace("%2e", ".").replace("%2E", ".");
    match lowered.as_str() {
        "." => 1,
        ".." => 2,
        _ => 0,
    }
}

pub fn safe_return_path(value: &str) -> Option<String> {
    if value.encode_utf16().count() > 2000 || value.chars().any(|character| character <= ' ') {
        return None;
    }
    let (before_hash, hash) = match value.split_once('#') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    let (path, query) = match before_hash.split_once('?') {
        Some((head, tail)) => (head, Some(tail)),
        None => (before_hash, None),
    };
    if !path.starts_with('/') || path.contains('\\') || encoded_path_bad(path) {
        return None;
    }
    let parts: Vec<&str> = path.split('/').collect();
    let mut segments: Vec<&str> = Vec::new();
    for segment in parts.iter().skip(1) {
        match dot_kind(segment) {
            1 => {}
            2 => {
                segments.pop();
            }
            _ => segments.push(segment),
        }
    }
    if parts.len() > 1 && dot_kind(parts[parts.len() - 1]) != 0 {
        segments.push("");
    }
    if !matches!(segments.first(), Some(&"holdings") | Some(&"platform")) {
        return None;
    }
    if segments.get(1).is_none_or(|slug| slug.is_empty()) {
        return None;
    }
    let mut out = format!("/{}", segments.join("/"));
    if let Some(query) = query {
        out.push('?');
        out.push_str(query);
    }
    if let Some(fragment) = hash {
        out.push('#');
        out.push_str(fragment);
    }
    Some(out)
}

pub fn login_href(current: &str) -> String {
    match safe_return_path(current) {
        Some(next) => format!("/login?next={}", escape(&next)),
        None => "/login".to_owned(),
    }
}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, PosError>> + Send + 'a>>;

pub trait PosPort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }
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
    fn add_line_with_modifiers<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        product: &'a str,
        quantity_milli: i64,
        discount_minor: i64,
        note: &'a str,
        modifiers: &'a [ModifierSelection],
    ) -> Fut<'a, ()> {
        let _ = (sale, version, product, quantity_milli, discount_minor, note, modifiers);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Adding a line with options is not available on this connection.".to_owned(),
            ))
        })
    }
    fn update_line<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        line: &'a str,
        quantity_milli: i64,
        discount_minor: i64,
        note: &'a str,
        modifiers: Option<&'a [ModifierSelection]>,
        expected_price_minor: Option<i64>,
        expected_catalog_version: Option<i64>,
    ) -> Fut<'a, ()> {
        let _ = (
            sale,
            version,
            line,
            quantity_milli,
            discount_minor,
            note,
            modifiers,
            expected_price_minor,
            expected_catalog_version,
        );
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Line option updates are not available on this connection.".to_owned(),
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
    fn split_sale_line<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        line: &'a str,
        quantity_milli: i64,
    ) -> Fut<'a, String> {
        let _ = (sale, version, line, quantity_milli);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Bill splitting is not available on this connection.".to_owned(),
            ))
        })
    }
    fn merge_sale<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        target: &'a str,
        target_version: i64,
    ) -> Fut<'a, ()> {
        let _ = (sale, version, target, target_version);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Bill merging is not available on this connection.".to_owned(),
            ))
        })
    }
    fn set_sale_customer<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        party: Option<&'a str>,
    ) -> Fut<'a, ()> {
        let _ = (sale, version, party);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Customer changes are not available on this connection.".to_owned(),
            ))
        })
    }
    fn search_customers<'a>(&'a self, _query: &'a str) -> Fut<'a, Vec<CustomerHit>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Customer search is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn create_customer<'a>(&'a self, _input: &'a CustomerCreate) -> Fut<'a, String> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Customer creation is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn discount_sale<'a>(&'a self, sale: &'a str, version: i64, amount_minor: i64) -> Fut<'a, ()> {
        let _ = (sale, version, amount_minor);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Bill discounts are not available on this connection.".to_owned(),
            ))
        })
    }
    fn approve_sale_discount<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        reason: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (sale, version, reason);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Discount approval is not available on this connection.".to_owned(),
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
    fn record_payment<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        method: &'a str,
        amount_minor: i64,
        reference: &'a str,
        payer_email: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (sale, version, method, amount_minor, reference, payer_email);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "This payment method is not available on this connection.".to_owned(),
            ))
        })
    }
    fn retry_payment<'a>(
        &'a self,
        payment: &'a str,
        version: i64,
        payer_email: Option<&'a str>,
    ) -> Fut<'a, ()> {
        let _ = (payment, version, payer_email);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Retrying the payment is not available on this connection.".to_owned(),
            ))
        })
    }
    fn cancel_payment<'a>(&'a self, payment: &'a str, version: i64) -> Fut<'a, ()> {
        let _ = (payment, version);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Cancelling the payment is not available on this connection.".to_owned(),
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
    fn request_advance_refund<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        reason: &'a str,
        amount_minor: i64,
        payout_shift: Option<&'a str>,
        nonce: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (sale, version, reason, amount_minor, payout_shift, nonce);
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Advance refund requests are not available on this connection.".to_owned(),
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
    fn close_shift<'a>(
        &'a self,
        id: &'a str,
        version: i64,
        counted_minor: i64,
        denominations: &'a [(i64, i64)],
    ) -> Fut<'a, ()> {
        let _ = (id, version, counted_minor, denominations);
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
    fn save_settings<'a>(&'a self, _save: &'a SettingsSave) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Saving POS settings is not available on this connection.".to_owned(),
            ))
        })
    }
    fn get_startup<'a>(&'a self) -> Fut<'a, StartupPage> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "POS startup is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn product_entry_choices<'a>(&'a self) -> Fut<'a, Vec<ProductEntryChoice>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "POS product entry is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn create_startup<'a>(&'a self, _kind: &'a str, _body: &'a Value) -> Fut<'a, String> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Creating a startup reference is not available on this connection.".to_owned(),
            ))
        })
    }
    fn bootstrap_settings<'a>(&'a self, _setup: &'a BootstrapSetup) -> Fut<'a, String> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Setting up POS is not available on this connection.".to_owned(),
            ))
        })
    }
    fn get_initial_stock<'a>(
        &'a self,
        _warehouse: Option<&'a str>,
        _product: Option<&'a str>,
        _date: Option<&'a str>,
    ) -> Fut<'a, InitialPage> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Initial stock is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_initial_record<'a>(&'a self, _id: &'a str) -> Fut<'a, InitialPage> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Initial stock count is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn create_initial_stock<'a>(&'a self, _body: &'a Value) -> Fut<'a, String> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Preparing an initial count is not available on this connection.".to_owned(),
            ))
        })
    }
    fn transition_initial_stock<'a>(
        &'a self,
        _id: &'a str,
        _action: &'a str,
        _version: i64,
        _reason: &'a str,
        _attachments: &'a [String],
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Initial count decisions are not available on this connection.".to_owned(),
            ))
        })
    }
    fn get_initial_flow<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<FlowView>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Initial count workflow is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn assign_initial_flow<'a>(
        &'a self,
        _id: &'a str,
        _step: &'a str,
        _user: &'a str,
        _expected_version: i64,
        _record_version: i64,
        _reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Assigning count responsibility is not available on this connection.".to_owned(),
            ))
        })
    }
    fn list_room_charge_reviews<'a>(
        &'a self,
        _property: Option<&'a str>,
    ) -> Fut<'a, Vec<RoomChargeReview>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Room-charge reviews are unavailable in this port.".to_owned(),
            ))
        })
    }
    fn review_room_charge<'a>(
        &'a self,
        _operation: &'a str,
        _id: &'a str,
        _version: i64,
        _reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Room-charge review is not available on this connection.".to_owned(),
            ))
        })
    }
    fn submit_room_charge<'a>(
        &'a self,
        _request: &'a RoomChargeSubmit,
    ) -> Fut<'a, RoomChargeSubmitReply> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Room-charge submission is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn submit_room_charge_with_operation<'a>(
        &'a self,
        request: &'a RoomChargeSubmit,
        sale_operation_id: Option<&'a str>,
    ) -> Fut<'a, RoomChargeSubmitReply> {
        match sale_operation_id {
            None => self.submit_room_charge(request),
            Some(_) => Box::pin(async move {
                Err(PosError::Unavailable(
                    "Room-charge submission with a sale operation is unavailable in this port."
                        .to_owned(),
                ))
            }),
        }
    }
    fn pair_status<'a>(&'a self, _pair_id: &'a str, _command_id: &'a str) -> Fut<'a, PairStatus> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Room-charge status is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_receipt<'a>(&'a self, _sale: &'a str) -> Fut<'a, Option<ReceiptSnapshot>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Receipt is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_cashier_record<'a>(
        &'a self,
        _app: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<CashierRecord>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Cashier record is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_housekeeping_record<'a>(
        &'a self,
        _app: &'a str,
        _branch: &'a str,
        _department: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<HousekeepingRecord>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Housekeeping record is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_front_desk_record<'a>(
        &'a self,
        _app: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<FrontDeskRecord>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Front-desk record is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_rooms_record<'a>(
        &'a self,
        _app: &'a str,
        _branch: &'a str,
        _department: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<RoomsRecord>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Rooms record is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_branch_rooms_record<'a>(
        &'a self,
        _app: &'a str,
        _branch: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<BranchRoomsRecord>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Branch rooms record is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_night_audit_record<'a>(
        &'a self,
        _app: &'a str,
        _branch: &'a str,
        _department: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<NightAuditRecord>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Night-audit record is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_today_record<'a>(
        &'a self,
        _app: &'a str,
        _branch: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<TodayRecord>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Today record is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_holdings_record<'a>(
        &'a self,
        _app: &'a str,
        _holding: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<HoldingsRecord>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Holdings record is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_holding_reservations_record<'a>(
        &'a self,
        _app: &'a str,
        _holding: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<HoldingReservationsRecord>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Holding reservations record is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_holding_night_audit_record<'a>(
        &'a self,
        _app: &'a str,
        _holding: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<HoldingNightAuditRecord>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Holding night-audit record is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_holding_today_record<'a>(
        &'a self,
        _app: &'a str,
        _holding: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<HoldingTodayRecord>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Holding today record is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn list_pending_transfers<'a>(&'a self) -> Fut<'a, PendingPage> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Pending transfers are unavailable in this port.".to_owned(),
            ))
        })
    }
    fn verify_transfer<'a>(
        &'a self,
        _payment: &'a str,
        _version: i64,
        _bank: &'a str,
        _bank_version: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Verifying a transfer is not available on this connection.".to_owned(),
            ))
        })
    }
    fn cancel_transfer<'a>(&'a self, _payment: &'a str, _version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Cancelling a transfer is not available on this connection.".to_owned(),
            ))
        })
    }
    fn get_package<'a>(&'a self) -> Fut<'a, Option<PackageNotice>> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Package access is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_push_settings<'a>(&'a self) -> Fut<'a, PushSettings> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Notification settings are unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_provider_connection<'a>(&'a self) -> Fut<'a, ProviderConnectionPage> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Provider connection is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn get_settlements<'a>(&'a self) -> Fut<'a, SettlementPage> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Provider settlements are unavailable in this port.".to_owned(),
            ))
        })
    }
    fn connect_provider<'a>(&'a self, _livemode: bool, _refresh: bool) -> Fut<'a, String> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Connecting a provider is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn attach_exception_provider<'a>(
        &'a self,
        _id: &'a str,
        _provider_id: &'a str,
        _accounting_date: &'a str,
        _reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Attaching a provider reference is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn retry_exception<'a>(
        &'a self,
        _id: &'a str,
        _accounting_date: &'a str,
        _reason: &'a str,
        _refund_email: Option<&'a str>,
        _refund_version: Option<i64>,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Retrying an exception is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn refresh_settlements<'a>(
        &'a self,
        _version: i64,
        _accounting_date: &'a str,
        _reason: &'a str,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Refreshing settlements is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn map_settlement<'a>(
        &'a self,
        _id: &'a str,
        _version: i64,
        _journal_id: &'a str,
        _reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Mapping a settlement is unavailable in this port.".to_owned(),
            ))
        })
    }
    fn match_settlement<'a>(
        &'a self,
        _id: &'a str,
        _version: i64,
        _bank_transaction_id: &'a str,
        _bank_version: i64,
        _reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Matching a settlement is unavailable in this port.".to_owned(),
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
    context_user: Option<String>,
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
            context_user: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        if !user_id.is_empty()
            && user_id.len() <= 256
            && user_id.chars().all(|ch| (' '..='~').contains(&ch))
        {
            self.context_user = Some(user_id);
        } else {
            self.context_user = None;
        }
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut blocked: Vec<&str> = CTX_HEADERS.iter().copied().collect();
        blocked.extend([
            "x-erpx-context-user",
            "x-erpx-requested-company",
            "x-erpx-context-role",
            "x-erpx-context-roles",
        ]);
        let mut out = public_headers(&self.headers, &blocked);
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
        if let Some(user_id) = &self.context_user {
            out.push(("x-erpx-context-user".to_owned(), user_id.clone()));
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

    fn pair_submit_url(&self) -> String {
        format!("{}/pos/room-charges", self.base)
    }

    fn pair_status_url(&self, pair_id: &str, command_id: &str) -> String {
        format!(
            "{}/api/v1/pos/pair-commands/{}/{}/status",
            self.base,
            escape(pair_id),
            escape(command_id)
        )
    }

    fn post_pair_submit(&self, body: &str, key: &str) -> Result<TransportResponse, PosError> {
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.pair_submit_url(), &headers, body)
            .map_err(|error| {
                PosError::Unavailable(format!(
                    "Room-charge outcome unknown ({error}); check pair status before resubmitting."
                ))
            })?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn submit_room_charge_wire(
        &self,
        request: &RoomChargeSubmit,
        operation: Option<&str>,
    ) -> Result<RoomChargeSubmitReply, PosError> {
        if !room_charge_submit_ok(request)
            || operation.is_some_and(|value| !pair_text(value))
        {
            return Err(PosError::Invalid(
                "Review the room charge and try again.".into(),
            ));
        }
        if !pair_scope_ok(&self.send_headers()) {
            return Err(PosError::Invalid(
                "Select an authorized POS branch workspace.".into(),
            ));
        }
        let mut body = serde_json::json!({
            "command_id": request.command_id,
            "pair_id": request.pair_id,
            "amount_minor": request.amount_minor,
            "property_id": request.property_id,
            "stay_id": request.stay_id,
            "account_id": request.account_id,
        });
        if let Some(operation) = operation {
            body["sale_operation_id"] = Value::String(operation.to_owned());
        }
        let reply = match self.post_pair_submit(&body.to_string(), &request.command_id) {
            Ok(reply) => reply,
            Err(error) => {
                let lost = matches!(
                    &error,
                    PosError::Unavailable(message)
                        if message.starts_with("Room-charge outcome unknown")
                );
                if lost && operation.is_none() {
                    if let Some(found) =
                        self.room_charge_reply_of_status(request, &request.command_id, None)
                    {
                        return Ok(found);
                    }
                }
                return Err(error);
            }
        };
        let reply = room_charge_submit_of(&reply.body, request, operation)?;
        if reply.status == PairCommandStatus::AwaitingOutcome {
            let command_id = reply.command_id.clone();
            let hash = reply.payload_hash.clone();
            if let Some(found) =
                self.room_charge_reply_of_status(request, &command_id, Some(&hash))
            {
                return Ok(found);
            }
        }
        Ok(reply)
    }

    fn pair_status_wire(
        &self,
        pair_id: &str,
        command_id: &str,
    ) -> Result<PairStatus, PosError> {
        let reply = self.get_pair_status(pair_id, command_id)?;
        let company = self
            .context
            .as_ref()
            .map(|context| context.company().to_owned());
        pair_status_of(
            &reply.body,
            pair_id,
            command_id,
            company.as_deref(),
            self.context_user.as_deref(),
        )
    }

    fn room_charge_reply_of_status(
        &self,
        request: &RoomChargeSubmit,
        command_id: &str,
        payload_hash: Option<&str>,
    ) -> Option<RoomChargeSubmitReply> {
        let status = self.pair_status_wire(&request.pair_id, command_id).ok()?;
        if payload_hash.is_some_and(|hash| hash != status.payload_hash) {
            return None;
        }
        let receipt = status.receipt.as_ref().map(|found| RoomChargeReceipt {
            command_id: status.command_id.clone(),
            pair_id: status.pair_id.clone(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload_hash: status.payload_hash.clone(),
            outcome: found.outcome,
            reason: found.reason.clone(),
            recorded_at: found.recorded_at,
            checked_at: found.checked_at,
        });
        Some(RoomChargeSubmitReply {
            command_id: status.command_id,
            status: status.status,
            payload_hash: status.payload_hash,
            held: status.held,
            inbox_sync: status.inbox_sync,
            receipt,
        })
    }

    fn get_pair_status(
        &self,
        pair_id: &str,
        command_id: &str,
    ) -> Result<TransportResponse, PosError> {
        let reply = self
            .transport
            .get(
                &self.pair_status_url(pair_id, command_id),
                &self.send_headers(),
            )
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

    fn push_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/push",
            self.base,
            escape(&self.slug)
        )
    }

    fn get_push_reply(&self) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.push_url(), &self.send_headers())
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

    fn customers_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/customers/search{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get_customers(&self, suffix: &str) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.customers_url(suffix), &self.send_headers())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn startup_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/startup{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get_startup_reply(&self) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.startup_url(""), &self.send_headers())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_product_entry(&self) -> Result<TransportResponse, PosError> {
        let url = format!("{}/api/v1/account/switcher-context", self.base);
        let reply = self
            .transport
            .get(&url, &self.send_headers())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post_startup(
        &self,
        kind: &str,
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
        let url = self.startup_url(&format!("/{}", escape(kind)));
        let reply = self
            .transport
            .post(&url, &headers, &body.to_string())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn initial_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/initial-physical-stock{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get_initial_reply(&self, suffix: &str) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.initial_url(suffix), &self.send_headers())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post_initial(
        &self,
        suffix: &str,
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
            .post(&self.initial_url(suffix), &headers, &body.to_string())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn room_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pos/room-charge-reversals{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get_room_reply(&self, suffix: &str) -> Result<TransportResponse, PosError> {
        if self.slug.is_empty() {
            return Err(PosError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.room_url(suffix), &self.send_headers())
            .map_err(PosError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn refunds_of(&self, sale: &str) -> Result<Vec<Refund>, PosError> {
        let suffix = format!("?sale={}", escape(sale));
        let reply = self.get_front(&suffix)?;
        let (data, context) = envelope_of(&reply.body)?;
        let company = self
            .context
            .as_ref()
            .map(|context| context.company().to_owned());
        if company.is_some()
            && data.get("companyId").and_then(Value::as_str).is_none()
        {
            return Err(PosError::Unavailable(
                "workspace company mismatch".to_owned(),
            ));
        }
        scope_ok(&data, company.as_deref())?;
        let branch = self
            .context
            .as_ref()
            .and_then(|context| context.branch())
            .map(|branch| branch.to_owned());
        branch_slug_scope_ok(&context, branch.as_deref())?;
        let department = self
            .context
            .as_ref()
            .and_then(|context| context.department())
            .map(|department| department.to_owned());
        department_slug_scope_ok(&context, department.as_deref())?;
        identity_scope_ok(
            &data,
            &context,
            self.context.as_ref(),
            self.context_user.as_deref(),
        )?;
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

fn transfer_unknown(action: &str, error: PosError) -> PosError {
    match error {
        PosError::Unavailable(message) => PosError::Unavailable(format!(
            "{message}; {action} outcome unknown; retry with the same idempotency key"
        )),
        other => other,
    }
}

fn pair_text(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn pair_hex64(value: &str) -> bool {
    value.chars().count() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn canonical_room_charge_id(value: &str) -> bool {
    value
        .strip_prefix("pos-room-charge-")
        .is_some_and(pair_hex64)
}

fn room_charge_submit_ok(request: &RoomChargeSubmit) -> bool {
    request.amount_minor > 0
        && pair_text(&request.command_id)
        && pair_text(&request.pair_id)
        && pair_text(&request.property_id)
        && pair_text(&request.stay_id)
        && pair_text(&request.account_id)
}

fn pair_scope_ok(headers: &[(String, String)]) -> bool {
    let branch = headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("x-erpx-workspace-branch") && !value.is_empty()
    });
    let department = headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("x-erpx-workspace-department") && !value.is_empty()
    });
    branch && !department
}

fn opt_reason(row: &Value) -> Option<Option<String>> {
    match row.get("reason") {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) => Some(Some(text.clone())),
        _ => None,
    }
}

fn pair_terminal(status: PairCommandStatus) -> bool {
    matches!(
        status,
        PairCommandStatus::Denied
            | PairCommandStatus::Partial
            | PairCommandStatus::Confirmed
            | PairCommandStatus::Conflicted
    )
}

fn pair_held_of(root: &Value) -> Option<Option<String>> {
    match root.get("held") {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) if !text.is_empty() => Some(Some(text.clone())),
        _ => None,
    }
}

fn pair_inbox_sync_of(root: &Value, command_id: &str) -> Option<PairInboxSync> {
    match root.get("inboxSync") {
        None | Some(Value::Null) => Some(PairInboxSync::not_attempted(command_id)),
        Some(row) => {
            let outcome = PairSyncOutcome::parse(&text_of(row, &["outcome"]))?;
            let code = req_text(row, "code").filter(|value| !value.is_empty())?;
            let case_opened = row.get("caseOpened")?.as_bool()?;
            let found = req_text(row, "commandId").filter(|value| !value.is_empty())?;
            if found != command_id {
                return None;
            }
            Some(PairInboxSync {
                outcome,
                code,
                case_opened,
                command_id: found,
            })
        }
    }
}

fn room_charge_receipt_of(
    row: &Value,
    request: &RoomChargeSubmit,
    bound_id: &str,
    hash: &str,
    operation: Option<&str>,
) -> Option<RoomChargeReceipt> {
    let command_id = req_text(row, "command_id")?;
    let pair_id = req_text(row, "pair_id")?;
    let package_id = req_text(row, "package_id").filter(|value| *value == "pos")?;
    let kind = req_text(row, "kind").filter(|value| *value == "charge_to_room")?;
    let payload_hash = req_text(row, "payload_hash")?;
    let outcome_text = text_of(row, &["outcome"]);
    let outcome = PairReceiptOutcome::parse(&outcome_text)?;
    let reason = opt_reason(row)?;
    let recorded_at = present_minor(row, &["recorded_at"])?;
    let checked_at = present_minor(row, &["checked_at"])?;
    let receipt_echo = match row.get("sale_operation_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => return None,
    };
    if command_id != bound_id
        || pair_id != request.pair_id
        || payload_hash != hash
        || receipt_echo.is_some_and(|echo| Some(echo.as_str()) != operation)
        || recorded_at < 0
        || checked_at < 0
    {
        return None;
    }
    Some(RoomChargeReceipt {
        command_id,
        pair_id,
        package_id,
        kind,
        payload_hash,
        outcome,
        reason,
        recorded_at,
        checked_at,
    })
}

fn room_charge_submit_of(
    body: &str,
    request: &RoomChargeSubmit,
    operation: Option<&str>,
) -> Result<RoomChargeSubmitReply, PosError> {
    let bad = || PosError::Unavailable("malformed room-charge reply".to_owned());
    let root: Value = serde_json::from_str(body).map_err(|_| bad())?;
    if !root.is_object() {
        return Err(bad());
    }
    let command_id = req_text(&root, "command_id")
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?;
    let status_text = text_of(&root, &["status"]);
    let status = PairCommandStatus::parse(&status_text).ok_or_else(bad)?;
    let payload_hash = req_text(&root, "payload_hash")
        .filter(|value| pair_hex64(value))
        .ok_or_else(bad)?;
    let echo = match root.get("sale_operation_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => return Err(bad()),
    };
    let bound_id = match operation {
        Some(operation) => {
            if echo.as_deref() != Some(operation)
                || !canonical_room_charge_id(&command_id)
            {
                return Err(bad());
            }
            command_id.clone()
        }
        None => {
            if echo.is_some() || command_id != request.command_id {
                return Err(bad());
            }
            command_id.clone()
        }
    };
    let held = pair_held_of(&root).ok_or_else(bad)?;
    let inbox_sync = pair_inbox_sync_of(&root, &bound_id).ok_or_else(bad)?;
    let receipt = match root.get("receipt") {
        Some(Value::Null) | None => None,
        Some(row) => Some(
            room_charge_receipt_of(row, request, &bound_id, &payload_hash, operation)
                .ok_or_else(bad)?,
        ),
    };
    if pair_terminal(status) != receipt.is_some()
        || receipt
            .as_ref()
            .is_some_and(|receipt| receipt.outcome.status() != status)
    {
        return Err(bad());
    }
    Ok(RoomChargeSubmitReply {
        command_id,
        status,
        payload_hash,
        held,
        inbox_sync,
        receipt,
    })
}

fn pair_status_receipt_of(row: &Value) -> Option<PairStatusReceipt> {
    let outcome_text = text_of(row, &["outcome"]);
    let outcome = PairReceiptOutcome::parse(&outcome_text)?;
    let reason = opt_reason(row)?;
    let recorded_at = present_minor(row, &["recordedAt"])?;
    let checked_at = present_minor(row, &["checkedAt"])?;
    if recorded_at < 0 || checked_at < 0 {
        return None;
    }
    Some(PairStatusReceipt {
        outcome,
        reason,
        recorded_at,
        checked_at,
    })
}

fn pair_status_of(
    body: &str,
    pair_id: &str,
    command_id: &str,
    company: Option<&str>,
    user: Option<&str>,
) -> Result<PairStatus, PosError> {
    let bad = || PosError::Unavailable("malformed pair status".to_owned());
    let root: Value = serde_json::from_str(body).map_err(|_| bad())?;
    if !root.is_object() {
        return Err(bad());
    }
    let found_command = req_text(&root, "commandId")
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?;
    let found_pair = req_text(&root, "pairId")
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?;
    let company_id = req_text(&root, "companyId")
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?;
    let branch_id = match root.get("branchId") {
        Some(Value::Null) | None => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => return Err(bad()),
    };
    let holding_id = req_text(&root, "holdingId")
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?;
    let user_id = req_text(&root, "userId")
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?;
    let status_text = text_of(&root, &["status"]);
    let status = PairCommandStatus::parse(&status_text).ok_or_else(bad)?;
    let payload_hash = req_text(&root, "payloadHash")
        .filter(|value| pair_hex64(value))
        .ok_or_else(bad)?;
    let checked_at = present_minor(&root, &["checkedAt"])
        .filter(|value| *value >= 0)
        .ok_or_else(bad)?;
    if found_command != command_id || found_pair != pair_id {
        return Err(bad());
    }
    let (Some(company_want), Some(user_want)) = (company, user) else {
        return Err(PosError::Unavailable(
            "pair status context required".to_owned(),
        ));
    };
    if company_id != company_want {
        return Err(PosError::Unavailable(
            "pair status company mismatch".to_owned(),
        ));
    }
    if user_id != user_want {
        return Err(PosError::Unavailable(
            "pair status user mismatch".to_owned(),
        ));
    }
    let held = pair_held_of(&root).ok_or_else(bad)?;
    let inbox_sync = pair_inbox_sync_of(&root, command_id).ok_or_else(bad)?;
    let receipt = match root.get("receipt") {
        Some(Value::Null) | None => None,
        Some(row) => Some(pair_status_receipt_of(row).ok_or_else(bad)?),
    };
    if pair_terminal(status) != receipt.is_some()
        || receipt
            .as_ref()
            .is_some_and(|receipt| receipt.outcome.status() != status)
    {
        return Err(bad());
    }
    Ok(PairStatus {
        command_id: found_command,
        pair_id: found_pair,
        company_id,
        branch_id,
        holding_id,
        user_id,
        status,
        payload_hash,
        checked_at,
        held,
        inbox_sync,
        receipt,
    })
}

fn line_of(row: &Value) -> Option<Line> {
    let id = row.get("id")?.as_str()?.to_owned();
    if id.is_empty() {
        return None;
    }
    let name = text_of(row, &["name"]);
    let note = match row.get("note") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) if text.chars().count() <= 500 => text.clone(),
        Some(_) => return None,
    };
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
        note,
        modifiers: line_modifiers_of(row)?,
    })
}

fn modifier_label_ok(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
}

fn modifier_group_of(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) if modifier_label_ok(text) => Some(Some(text.clone())),
        Some(_) => None,
    }
}

fn line_modifiers_of(row: &Value) -> Option<Vec<LineModifier>> {
    let raw = match row.get("modifiers_json").or_else(|| row.get("modifiersJson")) {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(Value::String(text)) if text.trim().is_empty() => return Some(Vec::new()),
        Some(Value::String(text)) => serde_json::from_str::<Value>(text).ok()?,
        Some(value @ Value::Array(_)) => value.clone(),
        Some(_) => return None,
    };
    let rows = raw.as_array()?;
    if rows.len() > 100 {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for entry in rows {
        if !entry.is_object() {
            return None;
        }
        let id = entry.get("id").and_then(Value::as_str)?;
        let name = entry.get("name").and_then(Value::as_str)?;
        if !modifier_label_ok(id) || !modifier_label_ok(name) || !seen.insert(id.to_owned()) {
            return None;
        }
        let price_minor = present_minor(entry, &["priceMinor", "price_minor"])?;
        if !(0..=9_007_199_254_740_991).contains(&price_minor) {
            return None;
        }
        let quantity = match entry.get("quantity") {
            None | Some(Value::Null) => 1,
            Some(Value::Number(_)) => {
                let found = entry.get("quantity").and_then(Value::as_i64)?;
                if !(1..=99).contains(&found) {
                    return None;
                }
                found
            }
            Some(_) => return None,
        };
        out.push(LineModifier {
            id: id.to_owned(),
            name: name.to_owned(),
            price_minor,
            quantity,
            group_id: modifier_group_of(entry, "groupId")?,
            group_name: modifier_group_of(entry, "groupName")?,
        });
    }
    Some(out)
}

fn modifier_selections_value(selections: &[ModifierSelection]) -> Result<Value, PosError> {
    let invalid = || PosError::Invalid("Review the selected product options.".to_owned());
    if selections.len() > 3000 {
        return Err(invalid());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for selection in selections {
        if !modifier_label_ok(&selection.choice_id)
            || !(1..=99).contains(&selection.quantity)
            || selection
                .group_id
                .as_ref()
                .is_some_and(|group| !modifier_label_ok(group))
            || !seen.insert(selection.choice_id.clone())
        {
            return Err(invalid());
        }
        let mut entry = serde_json::json!({
            "choiceId": selection.choice_id,
            "quantity": selection.quantity,
        });
        if let Some(group) = &selection.group_id {
            entry["groupId"] = Value::String(group.clone());
        }
        out.push(entry);
    }
    Ok(Value::Array(out))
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
        id: text_of(row, &["id"]),
        version: minor_of(row, &["version"]),
        payer_email: text_of(row, &["payer_email", "payerEmail"]),
        checkout_url: text_of(row, &["checkout_url", "checkoutUrl"]),
        qr_data: text_of(row, &["qr_data", "qrData"]),
        provider_confirmed: bool_of(row, &["provider_payment_confirmed", "providerConfirmed"]),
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

fn room_charge_enabled_of(data: &Value) -> bool {
    data.get("entitlements")
        .and_then(|entitlements| entitlements.get("roomChargeEnabled"))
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
        cash_expected_minor: opt_minor_of(row, "cash_expected_minor")
            .or_else(|| opt_minor_of(row, "cashExpectedMinor")),
        tender_totals: row
            .get("tender_totals")
            .or_else(|| row.get("tenderTotals"))
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(tender_of).collect())
            .unwrap_or_default(),
        version: minor_of(row, &["version"]),
    })
}

fn tender_of(row: &Value) -> Option<ShiftTender> {
    let method = text_of(row, &["method"]);
    if method.is_empty() {
        return None;
    }
    Some(ShiftTender {
        method,
        received_minor: present_minor(row, &["received_minor", "receivedMinor"])?,
        returned_minor: present_minor(row, &["returned_minor", "returnedMinor"])?,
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

fn scope_ok(data: &Value, company: Option<&str>) -> Result<(), PosError> {
    let found = data.get("companyId").and_then(Value::as_str);
    if company.is_some_and(|want| found.is_some_and(|found| found != want)) {
        return Err(PosError::Unavailable("workspace company mismatch".to_owned()));
    }
    Ok(())
}

fn branch_slug_scope_ok(context: &Value, branch: Option<&str>) -> Result<(), PosError> {
    if branch.is_some_and(|want| context.get("branchSlug").and_then(Value::as_str) != Some(want)) {
        return Err(PosError::Unavailable("workspace branch mismatch".to_owned()));
    }
    Ok(())
}

fn department_slug_scope_ok(
    context: &Value,
    department: Option<&str>,
) -> Result<(), PosError> {
    if department
        .is_some_and(|want| context.get("departmentSlug").and_then(Value::as_str) != Some(want))
    {
        return Err(PosError::Unavailable(
            "workspace department mismatch".to_owned(),
        ));
    }
    Ok(())
}

fn identity_scope_ok(
    data: &Value,
    context: &Value,
    held: Option<&Context>,
    user: Option<&str>,
) -> Result<(), PosError> {
    let mismatch = || PosError::Unavailable("workspace context mismatch".to_owned());
    if held.is_none() && user.is_none() {
        return Ok(());
    }
    if !context.is_object() {
        return Err(mismatch());
    }
    if let Some(user) = user {
        if data.get("userId").and_then(Value::as_str) != Some(user)
            || context.get("userId").and_then(Value::as_str) != Some(user)
        {
            return Err(mismatch());
        }
    }
    if let Some(held) = held {
        if context.get("companyId").and_then(Value::as_str) != Some(held.company())
            || context.get("assignmentId").and_then(Value::as_str) != Some(held.assignment())
            || context.get("revision").and_then(Value::as_u64) != Some(held.revision())
            || context.get("assignmentVersion").and_then(Value::as_u64)
                != Some(held.assignment_version())
        {
            return Err(mismatch());
        }
    }
    if !context
        .get("holdingId")
        .and_then(Value::as_str)
        .is_some_and(|holding| !holding.is_empty())
    {
        return Err(mismatch());
    }
    Ok(())
}

fn push_bad() -> PosError {
    PosError::Unavailable("invalid notification settings".into())
}

fn push_minute_of(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => {
            let minute = value.as_i64()?;
            if (0..=1439).contains(&minute) {
                Some(Some(minute))
            } else {
                None
            }
        }
    }
}

fn push_quiet_ok(start: Option<i64>, end: Option<i64>) -> bool {
    match (start, end) {
        (None, None) => true,
        (Some(start), Some(end)) => {
            (0..=1439).contains(&start) && (0..=1439).contains(&end) && start != end
        }
        _ => false,
    }
}

fn push_preferences_of(row: &Value) -> Option<PushPreferences> {
    let prefs = PushPreferences {
        enabled: row.get("enabled")?.as_bool()?,
        work_enabled: row.get("work_enabled")?.as_bool()?,
        mention_enabled: row.get("mention_enabled")?.as_bool()?,
        system_enabled: row.get("system_enabled")?.as_bool()?,
        calendar_enabled: row.get("calendar_enabled")?.as_bool()?,
        notice_enabled: row.get("notice_enabled")?.as_bool()?,
        quiet_start_minute: push_minute_of(row, "quiet_start_minute")?,
        quiet_end_minute: push_minute_of(row, "quiet_end_minute")?,
    };
    if push_quiet_ok(prefs.quiet_start_minute, prefs.quiet_end_minute) {
        Some(prefs)
    } else {
        None
    }
}

fn push_settings_of(body: &str) -> Result<PushSettings, PosError> {
    let data = data_of(body)?;
    let available = data
        .get("available")
        .and_then(Value::as_bool)
        .ok_or_else(push_bad)?;
    let public_key = match data.get("publicKey") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let key = value.as_str().ok_or_else(push_bad)?;
            if key.is_empty() || key.len() > 512 || key.chars().any(char::is_control) {
                return Err(push_bad());
            }
            Some(key.to_owned())
        }
    };
    let preferences = match data.get("preferences") {
        None | Some(Value::Null) => None,
        Some(row) if row.is_object() => Some(push_preferences_of(row).ok_or_else(push_bad)?),
        Some(_) => return Err(push_bad()),
    };
    let device_count = data
        .get("deviceCount")
        .and_then(Value::as_i64)
        .filter(|count| (0..=1_000_000).contains(count))
        .ok_or_else(push_bad)?;
    if !available && (public_key.is_some() || preferences.is_some() || device_count != 0) {
        return Err(push_bad());
    }
    Ok(PushSettings {
        available,
        public_key,
        preferences,
        device_count,
    })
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

fn split_receipt(body: &str, sale: &str) -> Result<String, PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if valid_uuid(id) && id != sale && data.get("version").is_none() {
        return Ok(id.to_owned());
    }
    Err(PosError::Unavailable("bill split receipt mismatch".to_owned()))
}

fn customer_created_receipt(body: &str, name: &str) -> Result<String, PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    let found = data.get("name").and_then(Value::as_str).unwrap_or_default();
    if !id.is_empty() && found == name {
        return Ok(id.to_owned());
    }
    Err(PosError::Unavailable("customer receipt mismatch".to_owned()))
}

pub(crate) fn customer_email_ok(email: &str) -> bool {
    email.chars().count() <= 254
        && !email.bytes().any(|b| b <= 0x20)
        && email.matches('@').count() == 1
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        })
}

fn discount_approve_receipt(body: &str, sale: &str) -> Result<(), PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if id == sale && data.get("version").is_none() {
        return Ok(());
    }
    Err(PosError::Unavailable(
        "discount approval receipt mismatch".to_owned(),
    ))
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

fn bootstrap_receipt(body: &str, setup: &BootstrapSetup, company: &str) -> Result<String, PosError> {
    fn bad() -> PosError {
        PosError::Unavailable("POS setup receipt mismatch".to_owned())
    }
    let data = data_of(body)?;
    let text = |key: &str| -> Result<String, PosError> {
        data.get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .map(str::to_owned)
            .ok_or_else(bad)
    };
    if text("id")? != company || text("mode")? != setup.mode {
        return Err(bad());
    }
    let register_id = text("registerId")?;
    text("registerName")?;
    let warehouse_id = text("warehouseId")?;
    let bank_account_id = text("bankAccountId")?;
    let reused = data
        .get("registerReused")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let created = data
        .get("accountsCreated")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if created.len() > 11 {
        return Err(bad());
    }
    for row in created {
        let item = row.as_object().ok_or_else(bad)?;
        if item.len() != 4 {
            return Err(bad());
        }
        for key in ["id", "code", "name", "category"] {
            if item
                .get(key)
                .and_then(Value::as_str)
                .is_none_or(|value| value.is_empty() || value.chars().count() > 200)
            {
                return Err(bad());
            }
        }
    }
    if setup.register_id.as_deref().is_some_and(|id| id != register_id) {
        return Err(bad());
    }
    if setup.register_id.is_some() && !reused {
        return Err(bad());
    }
    if setup.warehouse_id.as_deref().is_some_and(|id| id != warehouse_id) {
        return Err(bad());
    }
    if setup.bank_account_id.as_deref().is_some_and(|id| id != bank_account_id) {
        return Err(bad());
    }
    Ok(register_id)
}

fn envelope_of(body: &str) -> Result<(Value, Value), PosError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PosError::Unavailable(error.to_string()))?;
    let data = root
        .get("data")
        .cloned()
        .ok_or_else(|| PosError::Unavailable("missing data envelope".into()))?;
    let context = root.get("context").cloned().unwrap_or(Value::Null);
    Ok((data, context))
}

fn receipt_company_ok(data: &Value, context: &Value, company: Option<&str>) -> bool {
    let Some(want) = company else {
        return true;
    };
    [data, context].iter().all(|value| {
        value
            .get("companyId")
            .and_then(Value::as_str)
            .is_none_or(|found| found == want)
    })
}

fn complete_receipt(
    body: &str,
    sale: &str,
    version: i64,
    company: Option<&str>,
) -> Result<(), PosError> {
    let (data, context) = envelope_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    let state = data.get("state").and_then(Value::as_str).unwrap_or_default();
    let found = data.get("version").and_then(Value::as_i64);
    if id == sale
        && state == "completed"
        && (found == version.checked_add(1) || found == Some(version))
        && receipt_company_ok(&data, &context, company)
    {
        return Ok(());
    }
    Err(PosError::Unavailable("completion receipt mismatch".to_owned()))
}

fn payment_receipt(
    body: &str,
    sale: &str,
    version: i64,
    company: Option<&str>,
) -> Result<(), PosError> {
    let mismatch = || PosError::Unavailable("payment receipt mismatch".to_owned());
    let (data, context) = envelope_of(body)?;
    let Some(obj) = data.as_object() else {
        return Err(mismatch());
    };
    if obj.len() != 3
        || !obj
            .keys()
            .all(|key| matches!(key.as_str(), "id" | "version" | "saleId"))
    {
        return Err(mismatch());
    }
    let Some(expected) = version
        .checked_add(1)
        .filter(|value| (1..=9_007_199_254_740_991).contains(value))
    else {
        return Err(mismatch());
    };
    let id_ok = data
        .get("id")
        .and_then(Value::as_str)
        .is_some_and(|id| valid_uuid(id));
    let version_ok = data.get("version").is_some_and(|value| {
        (value.is_i64() || value.is_u64()) && value.as_i64() == Some(expected)
    });
    let company_ok = match company {
        None => true,
        Some(want) => context.get("companyId").and_then(Value::as_str) == Some(want),
    };
    if !sale.is_empty()
        && id_ok
        && version_ok
        && data.get("saleId").and_then(Value::as_str) == Some(sale)
        && company_ok
    {
        return Ok(());
    }
    Err(mismatch())
}

fn stripe_payment_receipt(
    body: &str,
    payment: &str,
    version: i64,
    operation: &str,
) -> Result<(), PosError> {
    let mismatch = || PosError::Unavailable("payment receipt mismatch".to_owned());
    let data = data_of(body)?;
    let Some(obj) = data.as_object() else {
        return Err(mismatch());
    };
    if obj.len() != 4
        || !obj
            .keys()
            .all(|key| matches!(key.as_str(), "id" | "version" | "queued" | "operation"))
    {
        return Err(mismatch());
    }
    let Some(expected) = version
        .checked_add(1)
        .filter(|value| (1..=9_007_199_254_740_991).contains(value))
    else {
        return Err(mismatch());
    };
    let id_ok = !payment.is_empty()
        && payment.chars().count() <= 200
        && data.get("id").and_then(Value::as_str) == Some(payment);
    let version_ok = data.get("version").is_some_and(|value| {
        (value.is_i64() || value.is_u64()) && value.as_i64() == Some(expected)
    });
    if id_ok
        && version_ok
        && data.get("queued").and_then(Value::as_bool) == Some(true)
        && data.get("operation").and_then(Value::as_str) == Some(operation)
    {
        return Ok(());
    }
    Err(mismatch())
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

fn day_close_of(row: &Value, company: Option<&str>, branch: Option<&str>) -> Option<DayClose> {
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
    if branch.is_some_and(|want| branch_id != want) {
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

fn closes_page_of(
    body: &str,
    company: Option<&str>,
    branch: Option<&str>,
) -> Result<DayClosePage, PosError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PosError::Unavailable(error.to_string()))?;
    let mut items = Vec::new();
    for row in rows_of(root.get("rows"), "day closes")? {
        items.push(
            day_close_of(row, company, branch)
                .ok_or_else(|| PosError::Unavailable("malformed day close row".to_owned()))?,
        );
    }
    Ok(DayClosePage {
        items,
        next_cursor: None,
    })
}

fn validate_receipt_scope(body: &str, expected: &[(&str, Option<&str>)]) -> Result<(), PosError> {
    let (data, context) = envelope_of(body)?;
    for (field, value) in expected {
        if let Some(want) = value {
            for row in [&data, &context] {
                if row.get(*field).is_some_and(|actual| actual.as_str() != Some(*want)) {
                    return Err(PosError::Unavailable("receipt scope mismatch".to_owned()));
                }
            }
        }
    }
    Ok(())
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
        can_accounting: perm_any_of(&context, "pos.accounting.prepare"),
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

fn settings_accounts_value(save: &SettingsSave) -> Result<Value, PosError> {
    let invalid = || PosError::Invalid("Choose the POS accounts.".to_owned());
    if save.accounts.len() != SETTINGS_ACCOUNT_KEYS.len() {
        return Err(invalid());
    }
    let mut map = serde_json::Map::new();
    for key in SETTINGS_ACCOUNT_KEYS {
        let value = save
            .accounts
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.trim())
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .ok_or_else(invalid)?;
        map.insert(key.to_owned(), Value::String(value.to_owned()));
    }
    if map.len() != SETTINGS_ACCOUNT_KEYS.len() {
        return Err(invalid());
    }
    Ok(Value::Object(map))
}

fn settings_save_receipt(body: &str, company: Option<&str>, version: i64) -> Result<(), PosError> {
    let data = data_of(body)?;
    let mismatch = || PosError::Unavailable("POS settings receipt mismatch".to_owned());
    let Some(fields) = data.as_object() else {
        return Err(mismatch());
    };
    if fields.len() != 3
        || !fields.contains_key("id")
        || !fields.contains_key("version")
        || !fields.contains_key("state")
    {
        return Err(mismatch());
    }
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
            if id.is_empty()
                || id.chars().count() > 200
                || id.contains(',')
                || id.chars().any(char::is_control)
                || seen.contains(&id.as_str())
            {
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

fn valid_ctx_key(value: &Option<String>) -> bool {
    value.as_ref().is_none_or(|key| {
        key.chars().count() == 64
            && key
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn vc(value: &str) -> bool {
    value.chars().count() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn ob<F: Fn() -> PosError>(row: &Value, key: &str, bad: &F) -> Result<Option<bool>, PosError> {
    match row.get(key) {
        None => Err(bad()),
        Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(bad()),
    }
}

fn ot<F: Fn() -> PosError>(row: &Value, key: &str, bad: &F) -> Result<Option<String>, PosError> {
    match row.get(key) {
        None => Err(bad()),
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(bad()),
    }
}

fn oi<F: Fn() -> PosError>(row: &Value, key: &str, bad: &F) -> Result<Option<i64>, PosError> {
    match row.get(key) {
        None => Err(bad()),
        Some(Value::Null) => Ok(None),
        Some(Value::Number(value)) => value.as_i64().map(Some).ok_or_else(bad),
        Some(_) => Err(bad()),
    }
}

fn oc<F: Fn() -> PosError>(row: &Value, key: &str, bad: &F) -> Result<Option<String>, PosError> {
    let value = ot(row, key, bad)?;
    if valid_ctx_key(&value) {
        Ok(value)
    } else {
        Err(bad())
    }
}

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn req_bool(row: &Value, key: &str) -> Option<bool> {
    row.get(key).and_then(Value::as_bool)
}

fn product_entry_choices_of(data: &Value) -> Option<Vec<ProductEntryChoice>> {
    let rows = data.get("workspaces")?.as_array()?;
    let mut choices = Vec::new();
    for row in rows {
        let product_id = req_text(row, "productId")?;
        if product_id != "pos" {
            continue;
        }
        choices.push(ProductEntryChoice {
            product_id,
            href: req_text(row, "key")?,
            holding_slug: row.get("scope")?.get("holdingSlug")?.as_str()?.to_owned(),
        });
    }
    Some(choices)
}

fn startup_charts_of(data: &Value) -> Result<Vec<StartupChart>, PosError> {
    let mut out = Vec::new();
    for row in rows_of(data.get("charts"), "charts")? {
        let chart = StartupChart {
            id: req_text(row, "id").filter(|value| !value.is_empty()).ok_or_else(|| PosError::Unavailable("malformed chart".to_owned()))?,
            name: req_text(row, "name").ok_or_else(|| PosError::Unavailable("malformed chart".to_owned()))?,
            base_currency: req_text(row, "baseCurrency").ok_or_else(|| PosError::Unavailable("malformed chart".to_owned()))?,
        };
        out.push(chart);
    }
    Ok(out)
}

fn startup_accounts_of(data: &Value) -> Result<Vec<StartupAccount>, PosError> {
    let mut out = Vec::new();
    for row in rows_of(data.get("accounts"), "accounts")? {
        let account = StartupAccount {
            id: req_text(row, "id").filter(|value| !value.is_empty()).ok_or_else(|| PosError::Unavailable("malformed account".to_owned()))?,
            chart_id: req_text(row, "chartId").ok_or_else(|| PosError::Unavailable("malformed account".to_owned()))?,
            code: req_text(row, "code").ok_or_else(|| PosError::Unavailable("malformed account".to_owned()))?,
            name: req_text(row, "name").ok_or_else(|| PosError::Unavailable("malformed account".to_owned()))?,
            category: req_text(row, "category").ok_or_else(|| PosError::Unavailable("malformed account".to_owned()))?,
            currency: req_text(row, "currency").ok_or_else(|| PosError::Unavailable("malformed account".to_owned()))?,
            control_kind: req_text(row, "controlKind").ok_or_else(|| PosError::Unavailable("malformed account".to_owned()))?,
        };
        out.push(account);
    }
    Ok(out)
}

fn startup_page_of(body: &str) -> Result<StartupPage, PosError> {
    let data = data_of(body)?;
    let pre = data.get("prerequisites").ok_or_else(|| PosError::Unavailable("missing prerequisites".to_owned()))?;
    let map = data.get("mapping").ok_or_else(|| PosError::Unavailable("missing mapping".to_owned()))?;
    let work = data.get("workspace").ok_or_else(|| PosError::Unavailable("missing startup workspace".to_owned()))?;
    let bad = || PosError::Unavailable("malformed startup view".to_owned());
    let mut periods = Vec::new();
    for row in rows_of(pre.get("periods"), "periods")? {
        periods.push(StartupPeriod {
            id: req_text(row, "id").ok_or_else(bad)?,
            name: req_text(row, "name").ok_or_else(bad)?,
            start_date: req_text(row, "startDate").ok_or_else(bad)?,
            end_date: req_text(row, "endDate").ok_or_else(bad)?,
            state: req_text(row, "state").ok_or_else(bad)?,
        });
    }
    let mut rates = Vec::new();
    for row in rows_of(pre.get("rates"), "rates")? {
        rates.push(StartupRate {
            id: req_text(row, "id").ok_or_else(bad)?,
            currency: req_text(row, "currency").ok_or_else(bad)?,
            effective_date: req_text(row, "effectiveDate").ok_or_else(bad)?,
            currency_per_usd: req_text(row, "currencyPerUsd").ok_or_else(bad)?,
        });
    }
    let pre_company = req_text(pre, "companyId")
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?;
    let pre_configured = ob(pre, "configured", &bad)?;
    let pre_ctx = oc(pre, "contextKey", &bad)?;
    let pre_reason = ot(pre, "unavailableReason", &bad)?;
    let pre_available = req_bool(pre, "available").ok_or_else(bad)?;
    let c_chart = req_bool(pre, "canCreateChart").ok_or_else(bad)?;
    let c_account = req_bool(pre, "canCreateAccount").ok_or_else(bad)?;
    let c_period = req_bool(pre, "canCreatePeriod").ok_or_else(bad)?;
    let c_rate = req_bool(pre, "canConfirmRate").ok_or_else(bad)?;
    let pre_unsupported = req_bool(pre, "unsupportedExistingMapping").ok_or_else(bad)?;
    let pre_charts = startup_charts_of(pre)?;
    let pre_accounts = startup_accounts_of(pre)?;
    let pre_ok = if pre_available {
        pre_configured.is_some()
            && pre_ctx.is_some()
            && match pre_reason.as_deref() {
                None => true,
                Some("history-requires-review") => pre_configured == Some(false),
                Some(_) => false,
            }
    } else {
        pre_configured.is_none()
            && pre_ctx.is_none()
            && !c_chart
            && !c_account
            && !c_period
            && !c_rate
            && !pre_unsupported
            && pre_charts.is_empty()
            && pre_accounts.is_empty()
            && periods.is_empty()
            && rates.is_empty()
            && matches!(
                pre_reason.as_deref(),
                Some("authority-required" | "purchase-required" | "history-requires-review")
            )
    };
    if !pre_ok {
        return Err(bad());
    }
    let prerequisites = StartupPrereq {
        company_id: pre_company.clone(),
        available: pre_available,
        configured: pre_configured,
        context_key: pre_ctx,
        can_create_chart: c_chart,
        can_create_account: c_account,
        can_create_period: c_period,
        can_confirm_rate: c_rate,
        unsupported_existing_mapping: pre_unsupported,
        unavailable_reason: pre_reason.unwrap_or_default(),
        charts: pre_charts,
        accounts: pre_accounts,
        periods,
        rates,
    };
    let map_company = req_text(map, "companyId")
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?;
    let map_configured = ob(map, "configured", &bad)?;
    let map_version = oi(map, "version", &bad)?;
    let map_ctx = oc(map, "contextKey", &bad)?;
    let map_reason = ot(map, "unavailableReason", &bad)?;
    let map_available = req_bool(map, "available").ok_or_else(bad)?;
    let can_configure = req_bool(map, "canConfigure").ok_or_else(bad)?;
    let requires_defaults = req_bool(map, "requiresApprovedDefaults").ok_or_else(bad)?;
    let map_unsupported = req_bool(map, "unsupportedExistingMapping").ok_or_else(bad)?;
    let configuration = match map.get("configuration") {
        None => return Err(bad()),
        Some(Value::Null) => None,
        Some(raw) => {
            if !raw.is_object() {
                return Err(bad());
            }
            let mut pairs = Vec::new();
            for key in ["chartId", "currency", "receivableAccountId", "payableAccountId", "revenueAccountId", "inventoryAccountId", "clearingAccountId", "cogsAccountId", "inputTaxAccountId", "outputTaxAccountId", "cashAccountId"] {
                let value = req_text(raw, key).ok_or_else(bad)?;
                if key == "currency" {
                    if !vc(&value) {
                        return Err(bad());
                    }
                } else if value.is_empty() {
                    return Err(bad());
                }
                pairs.push((key.to_owned(), value));
            }
            Some(pairs)
        }
    };
    let defaults = match map.get("expectedSalesDefaults") {
        None => return Err(bad()),
        Some(Value::Null) => None,
        Some(raw) => Some((
            req_text(raw, "id")
                .filter(|value| !value.is_empty())
                .ok_or_else(bad)?,
            raw.get("version")
                .and_then(Value::as_i64)
                .filter(|value| *value >= 1)
                .ok_or_else(bad)?,
        )),
    };
    let map_charts = startup_charts_of(map)?;
    let map_accounts = startup_accounts_of(map)?;
    let map_ok = if map_available {
        let version_matches = match map_configured {
            Some(true) => map_version == Some(1) && configuration.is_some(),
            Some(false) => map_version == Some(0) && configuration.is_none(),
            None => false,
        };
        version_matches
            && map_ctx.is_some()
            && matches!(
                map_reason.as_deref(),
                None | Some("history-requires-review" | "sales-defaults-required")
            )
            && (map_configured != Some(true) || map_reason.is_none())
    } else {
        map_configured.is_none()
            && map_version.is_none()
            && !can_configure
            && map_ctx.is_none()
            && configuration.is_none()
            && map_charts.is_empty()
            && map_accounts.is_empty()
            && defaults.is_none()
            && !requires_defaults
            && !map_unsupported
            && matches!(
                map_reason.as_deref(),
                Some(
                    "authority-required"
                        | "purchase-required"
                        | "history-requires-review"
                        | "sales-defaults-required"
                )
            )
    };
    if !map_ok {
        return Err(bad());
    }
    let mapping = StartupMapping {
        company_id: map_company.clone(),
        available: map_available,
        configured: map_configured,
        version: map_version,
        can_configure,
        context_key: map_ctx,
        configuration,
        charts: map_charts,
        accounts: map_accounts,
        expected_sales_defaults: defaults,
        requires_approved_defaults: requires_defaults,
        unsupported_existing_mapping: map_unsupported,
        unavailable_reason: map_reason.unwrap_or_default(),
    };
    let work_company = req_text(work, "companyId")
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?;
    let work_configured = ob(work, "configured", &bad)?;
    let work_settings = oi(work, "settingsVersion", &bad)?;
    let work_ctx = oc(work, "contextKey", &bad)?;
    let work_currency = ot(work, "documentCurrency", &bad)?;
    if work_currency.as_deref().is_some_and(|value| !vc(value)) {
        return Err(bad());
    }
    let work_reason = ot(work, "unavailableReason", &bad)?;
    let work_available = req_bool(work, "available").ok_or_else(bad)?;
    let w_warehouse = req_bool(work, "canCreateWarehouse").ok_or_else(bad)?;
    let w_product = req_bool(work, "canCreateProduct").ok_or_else(bad)?;
    let w_initial = req_bool(work, "canPrepareInitialStock").ok_or_else(bad)?;
    let w_bootstrap = req_bool(work, "canBootstrap").ok_or_else(bad)?;
    let w_catalogue = req_bool(work, "canConfigureCatalogue").ok_or_else(bad)?;
    let w_accounting = req_bool(work, "canApproveAccounting").ok_or_else(bad)?;
    let w_prepared = req_bool(work, "accountingPrepared").ok_or_else(bad)?;
    let w_approved = req_bool(work, "accountingApproved").ok_or_else(bad)?;
    if pre_company != map_company || map_company != work_company {
        return Err(PosError::Unavailable("startup company mismatch".to_owned()));
    }
    let pair_rows = |key: &str, data: &Value| -> Result<Vec<(String, String)>, PosError> {
        let mut out = Vec::new();
        for row in rows_of(data.get(key), key)? {
            out.push((req_text(row, "id").ok_or_else(bad)?, req_text(row, "name").ok_or_else(bad)?));
        }
        Ok(out)
    };
    let mut warehouses = Vec::new();
    for row in rows_of(work.get("warehouses"), "warehouses")? {
        warehouses.push(StartupWarehouse {
            id: req_text(row, "id").ok_or_else(bad)?,
            branch_id: req_text(row, "branchId").ok_or_else(bad)?,
            code: req_text(row, "code").ok_or_else(bad)?,
            name: req_text(row, "name").ok_or_else(bad)?,
            status: req_text(row, "status").ok_or_else(bad)?,
        });
    }
    let mut products = Vec::new();
    for row in rows_of(work.get("products"), "products")? {
        products.push(StartupProduct {
            id: req_text(row, "id").ok_or_else(bad)?,
            sku: req_text(row, "sku").ok_or_else(bad)?,
            name: req_text(row, "name").ok_or_else(bad)?,
            item_type: req_text(row, "itemType").ok_or_else(bad)?,
            tracking_mode: req_text(row, "trackingMode").ok_or_else(bad)?,
            unit: req_text(row, "unit").unwrap_or_default(),
        });
    }
    let mut registers = Vec::new();
    for row in rows_of(work.get("registers"), "registers")? {
        registers.push((
            req_text(row, "id").ok_or_else(bad)?,
            req_text(row, "name").ok_or_else(bad)?,
            req_bool(row, "active").unwrap_or(false),
            req_text(row, "mode").ok_or_else(bad)?,
        ));
    }
    let bank_accounts = pair_rows("bankAccounts", work)?;
    let branches = pair_rows("branches", work)?;
    let work_ok = if work_available {
        let settings_matches = match work_configured {
            Some(true) => work_settings.is_some(),
            Some(false) => work_settings.is_none(),
            None => false,
        };
        settings_matches
            && work_ctx.is_some()
            && matches!(
                work_reason.as_deref(),
                None | Some("posting-setup-required" | "unsupported-existing-mapping")
            )
    } else {
        work_ctx.is_none()
            && work_currency.is_none()
            && !w_warehouse
            && !w_product
            && !w_initial
            && !w_bootstrap
            && !w_catalogue
            && !w_accounting
            && work_configured.is_none()
            && work_settings.is_none()
            && !w_prepared
            && !w_approved
            && bank_accounts.is_empty()
            && branches.is_empty()
            && warehouses.is_empty()
            && products.is_empty()
            && registers.is_empty()
            && matches!(
                work_reason.as_deref(),
                Some(
                    "authority-required"
                        | "purchase-required"
                        | "posting-setup-required"
                        | "unsupported-existing-mapping"
                )
            )
    };
    if !work_ok {
        return Err(bad());
    }
    let workspace = StartupWorkspace {
        company_id: work_company,
        available: work_available,
        context_key: work_ctx,
        document_currency: work_currency,
        can_create_warehouse: w_warehouse,
        can_create_product: w_product,
        can_prepare_initial_stock: w_initial,
        can_bootstrap: w_bootstrap,
        can_configure_catalogue: w_catalogue,
        can_approve_accounting: w_accounting,
        accounting_prepared: w_prepared,
        accounting_approved: w_approved,
        unavailable_reason: work_reason.unwrap_or_default(),
        bank_accounts,
        branches,
        warehouses,
        products,
        registers,
    };
    Ok(StartupPage { prerequisites, mapping, workspace })
}

fn created_id(body: &str, label: &str) -> Result<String, PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if id.is_empty() {
        return Err(PosError::Unavailable(format!("{label} receipt mismatch")));
    }
    Ok(id.to_owned())
}

fn rows_of<'a>(value: Option<&'a Value>, label: &str) -> Result<&'a Vec<Value>, PosError> {
    value
        .and_then(Value::as_array)
        .ok_or_else(|| PosError::Unavailable(format!("missing {label} list")))
}

fn initial_page_of(body: &str) -> Result<InitialPage, PosError> {
    let data = data_of(body)?;
    let bad = || PosError::Unavailable("malformed initial stock view".to_owned());
    let company_id = req_text(&data, "companyId")
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?;
    let context_key = oc(&data, "contextKey", &bad)?;
    let currency = ot(&data, "currency", &bad)?;
    let _doc_currency = ot(&data, "documentCurrency", &bad)?;
    let reason = ot(&data, "unavailableReason", &bad)?;
    let available = req_bool(&data, "available").ok_or_else(bad)?;
    let can_prepare = req_bool(&data, "canPrepare").ok_or_else(bad)?;
    let selection = data.get("selection").ok_or_else(bad)?;
    let readiness = data.get("readiness").ok_or_else(bad)?;
    let mut warehouses = Vec::new();
    for row in rows_of(data.get("warehouses"), "warehouses")? {
        warehouses.push(InitialWarehouse {
            id: req_text(row, "id").filter(|value| !value.is_empty()).ok_or_else(bad)?,
            name: req_text(row, "name").ok_or_else(bad)?,
            branch_id: req_text(row, "branchId").unwrap_or_default(),
        });
    }
    let mut branches = Vec::new();
    for row in rows_of(data.get("branches"), "branches")? {
        branches.push((req_text(row, "id").filter(|value| !value.is_empty()).ok_or_else(bad)?, req_text(row, "name").ok_or_else(bad)?));
    }
    let mut products = Vec::new();
    for row in rows_of(data.get("products"), "products")? {
        products.push(InitialProduct {
            id: req_text(row, "id").filter(|value| !value.is_empty()).ok_or_else(bad)?,
            sku: req_text(row, "sku").filter(|value| !value.is_empty()).ok_or_else(bad)?,
            name: req_text(row, "name").ok_or_else(bad)?,
            unit: req_text(row, "unit").unwrap_or_default(),
            tracking_mode: req_text(row, "trackingMode").unwrap_or_default(),
        });
    }
    let record = match data.get("record") {
        None | Some(Value::Null) => None,
        Some(raw) => {
            if raw.get("sourceKind").and_then(Value::as_str) != Some("pos-initial-physical-stock-count") {
                return Err(bad());
            }
            let mut lots = Vec::new();
            for row in rows_of(raw.get("lots"), "lots")? {
                lots.push(InitialLot {
                    lot_code: req_text(row, "lotCode").unwrap_or_default(),
                    serial_number: req_text(row, "serialNumber").unwrap_or_default(),
                    counted_quantity: req_text(row, "countedQuantity").ok_or_else(bad)?,
                    unit_cost: req_text(row, "unitCost").unwrap_or_default(),
                });
            }
            let mut decisions = Vec::new();
            for row in rows_of(raw.get("decisions"), "decisions")? {
                decisions.push((
                    req_text(row, "action").ok_or_else(bad)?,
                    req_text(row, "reason").unwrap_or_default(),
                    req_text(row, "actorName").unwrap_or_default(),
                ));
            }
            let version = raw.get("version").and_then(Value::as_i64).ok_or_else(bad)?;
            if version < 1 {
                return Err(bad());
            }
            Some(InitialRecord {
                id: req_text(raw, "id").filter(|value| !value.is_empty()).ok_or_else(bad)?,
                number: req_text(raw, "number").ok_or_else(bad)?,
                status: req_text(raw, "status").filter(|value| !value.is_empty()).ok_or_else(bad)?,
                version,
                count_date: req_text(raw, "countDate").unwrap_or_default(),
                reason: req_text(raw, "reason").unwrap_or_default(),
                warehouse_name: req_text(raw, "warehouseName").unwrap_or_default(),
                sku: req_text(raw, "sku").unwrap_or_default(),
                product_name: req_text(raw, "productName").unwrap_or_default(),
                unit: req_text(raw, "unit").unwrap_or_default(),
                tracking_mode: req_text(raw, "trackingMode").unwrap_or_default(),
                counted_quantity: req_text(raw, "countedQuantity").unwrap_or_default(),
                counted_value: req_text(raw, "countedValue").unwrap_or_default(),
                unit_cost: req_text(raw, "unitCost").unwrap_or_default(),
                journal_id: ot(raw, "journalId", &bad)?.unwrap_or_default(),
                can_submit: req_bool(raw, "canSubmit").unwrap_or(false),
                can_approve: req_bool(raw, "canApprove").unwrap_or(false),
                can_post: req_bool(raw, "canPost").unwrap_or(false),
                can_reject: req_bool(raw, "canReject").unwrap_or(false),
                can_cancel: req_bool(raw, "canCancel").unwrap_or(false),
                lots,
                decisions,
            })
        }
    };
    if !available && (context_key.is_some() || can_prepare || record.is_some()) {
        return Err(bad());
    }
    Ok(InitialPage {
        company_id,
        available,
        currency: currency.unwrap_or_default(),
        context_key,
        unavailable_reason: reason.unwrap_or_default(),
        can_prepare,
        sel_warehouse: ot(selection, "warehouseId", &bad)?.unwrap_or_default(),
        sel_product: ot(selection, "productId", &bad)?.unwrap_or_default(),
        sel_date: ot(selection, "countDate", &bad)?.unwrap_or_default(),
        readiness_posting: req_bool(readiness, "postingConfigured").ok_or_else(bad)?,
        readiness_variance: req_bool(readiness, "varianceAccountAvailable").ok_or_else(bad)?,
        readiness_period: req_bool(readiness, "postingPeriodAvailable").ok_or_else(bad)?,
        warehouses,
        branches,
        products,
        record,
    })
}

fn room_rows_of(
    body: &str,
    company: Option<&str>,
    property: Option<&str>,
) -> Result<Vec<RoomChargeReview>, PosError> {
    let data = data_of(body)?;
    let rows = data.as_array().ok_or_else(|| PosError::Unavailable("malformed room-charge queue".to_owned()))?;
    let bad = || PosError::Unavailable("malformed room-charge review".to_owned());
    let mut out = Vec::new();
    for row in rows {
        if company.is_some_and(|want| req_text(row, "company_id").as_deref() != Some(want)) {
            return Err(PosError::Unavailable("workspace company mismatch".to_owned()));
        }
        let state = req_text(row, "state").ok_or_else(bad)?;
        let stage = req_text(row, "stage").ok_or_else(bad)?;
        if !(state == "requested" && stage == "pos" || state == "pos_approved" && stage == "pms") {
            return Err(bad());
        }
        let version = row.get("version").and_then(Value::as_i64).ok_or_else(bad)?;
        if version < 1 {
            return Err(bad());
        }
        out.push(RoomChargeReview {
            id: req_text(row, "id").filter(|value| !value.is_empty()).ok_or_else(bad)?,
            number: req_text(row, "number").unwrap_or_default(),
            state,
            stage,
            version,
            sale_id: req_text(row, "sale_id").ok_or_else(bad)?,
            property_id: {
                let found = req_text(row, "property_id").ok_or_else(bad)?;
                if property.is_some_and(|want| found != want) {
                    return Err(PosError::Unavailable(
                        "room-charge property mismatch".to_owned(),
                    ));
                }
                found
            },
            branch_id: req_text(row, "branch_id").unwrap_or_default(),
            amount_minor: row.get("amount_minor").and_then(Value::as_i64).ok_or_else(bad)?,
            reason: req_text(row, "reason").unwrap_or_default(),
            requested_by: req_text(row, "requested_by").unwrap_or_default(),
            can_act: req_bool(row, "canAct").ok_or_else(bad)?,
            can_approve: req_bool(row, "canApprove").ok_or_else(bad)?,
            source_current: req_bool(row, "source_current").ok_or_else(bad)?,
            reason_disabled: req_text(row, "reasonDisabled").unwrap_or_default(),
        });
    }
    Ok(out)
}

fn room_receipt(body: &str, operation: &str, id: &str, version: i64) -> Result<(), PosError> {
    let data = data_of(body)?;
    let bad = || PosError::Unavailable("room-charge review receipt mismatch".to_owned());
    if data.get("id").and_then(Value::as_str) != Some(id) {
        return Err(bad());
    }
    let state = data.get("state").and_then(Value::as_str).unwrap_or_default();
    let found = data.get("version").and_then(Value::as_i64);
    let bumped = found.is_some_and(|value| value > version);
    let ok = match operation {
        "room_charge_reversal.approve_pos" => state == "pos_approved" && bumped,
        "room_charge_reversal.reject_pos" | "room_charge_reversal.reject_pms" => state == "rejected" && bumped,
        "room_charge_reversal.approve_pms" => {
            state == "room_charge_reversed"
                && data.get("reversalEntryId").and_then(Value::as_str).is_some_and(|value| !value.is_empty())
                && data.get("restoredCostMinor").and_then(Value::as_i64).is_some()
                && data.get("wastedCostMinor").and_then(Value::as_i64).is_some()
        }
        _ => false,
    };
    if ok { Ok(()) } else { Err(bad()) }
}

fn provider_connection_of(row: &Value) -> Option<ProviderConnection> {
    if !row.is_object() {
        return None;
    }
    let account_id = text_of(row, &["account_id", "accountId"]);
    if account_id.is_empty() || account_id.chars().count() > 200 {
        return None;
    }
    let version = present_minor(row, &["version"])?;
    if version < 1 {
        return None;
    }
    Some(ProviderConnection {
        account_id,
        livemode: bool_of(row, &["livemode"]),
        state: text_of(row, &["state"]),
        version,
        charges_enabled: bool_of(row, &["charges_enabled", "chargesEnabled"]),
        payouts_enabled: bool_of(row, &["payouts_enabled", "payoutsEnabled"]),
        card_enabled: bool_of(row, &["card_enabled", "cardEnabled"]),
        promptpay_enabled: bool_of(row, &["promptpay_enabled", "promptpayEnabled"]),
        onboarding_url: text_of(row, &["onboarding_url", "onboardingUrl"]),
    })
}

fn provider_job_of(row: &Value) -> Option<ProviderJob> {
    if !row.is_object() {
        return None;
    }
    let id = row.get("id")?.as_str()?.to_owned();
    let kind = text_of(row, &["kind"]);
    if id.is_empty() || id.chars().count() > 200 || kind.is_empty() {
        return None;
    }
    let refund_version = row
        .get("refund_version")
        .or_else(|| row.get("refundVersion"))
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1);
    Some(ProviderJob {
        id,
        kind,
        record_id: text_of(row, &["record_id", "recordId"]),
        state: text_of(row, &["state"]),
        last_error: text_of(row, &["last_error", "lastError"]),
        refund_version,
    })
}

fn settlement_of(row: &Value) -> Option<SettlementRow> {
    if !row.is_object() {
        return None;
    }
    let id = row.get("id")?.as_str()?.to_owned();
    if id.is_empty() || id.chars().count() > 200 {
        return None;
    }
    let version = present_minor(row, &["version"])?;
    if version < 1 {
        return None;
    }
    let opt_text = |keys: &[&str]| {
        let value = text_of(row, keys);
        if value.is_empty() { None } else { Some(value) }
    };
    Some(SettlementRow {
        id,
        kind: text_of(row, &["kind"]),
        provider_id: text_of(row, &["provider_id", "providerId"]),
        amount_minor: present_minor(row, &["amount_minor", "amountMinor"])?,
        fee_minor: present_minor(row, &["fee_minor", "feeMinor"])?,
        currency: text_of(row, &["currency"]),
        state: text_of(row, &["state"]),
        journal_id: opt_text(&["journal_id", "journalId"]),
        bank_transaction_id: opt_text(&["bank_transaction_id", "bankTransactionId"]),
        version,
    })
}

fn bank_txn_of(row: &Value) -> Option<BankTxn> {
    if !row.is_object() {
        return None;
    }
    let id = row.get("id")?.as_str()?.to_owned();
    if id.is_empty() || id.chars().count() > 200 {
        return None;
    }
    let version = present_minor(row, &["version"])?;
    if version < 1 {
        return None;
    }
    Some(BankTxn {
        id,
        transaction_date: text_of(row, &["transaction_date", "transactionDate"]),
        description: text_of(row, &["description"]),
        amount_minor: present_minor(row, &["amount_minor", "amountMinor"])?,
        currency: text_of(row, &["currency"]),
        version,
    })
}

fn backoffice_company(data: &Value, company: Option<&str>) -> Result<String, PosError> {
    let company_id = data
        .get("companyId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if company_id.is_empty() || company_id.chars().count() > 200 {
        return Err(PosError::Unavailable("malformed POS workspace".to_owned()));
    }
    if company.is_some_and(|want| company_id != want) {
        return Err(PosError::Unavailable(
            "POS workspace company mismatch".to_owned(),
        ));
    }
    Ok(company_id.to_owned())
}

fn backoffice_branch(data: &Value) -> Option<String> {
    match data.get("branchId") {
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => None,
    }
}

fn provider_connection_page_of(body: &str, company: Option<&str>) -> Result<ProviderConnectionPage, PosError> {
    let malformed = || PosError::Unavailable("malformed provider connection".to_owned());
    let root: Value =
        serde_json::from_str(body).map_err(|error| PosError::Unavailable(error.to_string()))?;
    let data = root
        .get("data")
        .ok_or_else(|| PosError::Unavailable("missing data envelope".into()))?;
    if !data.is_object() {
        return Err(malformed());
    }
    let company_id = backoffice_company(data, company)?;
    let connection = match data.get("connection") {
        None | Some(Value::Null) => None,
        Some(raw) => Some(provider_connection_of(raw).ok_or_else(malformed)?),
    };
    let job_rows = data
        .get("jobs")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut jobs = Vec::new();
    for row in job_rows {
        jobs.push(provider_job_of(row).ok_or_else(malformed)?);
    }
    let context = root.get("context").cloned().unwrap_or(Value::Null);
    let finance = perm_any_of(data, "finance.approve") || perm_any_of(&context, "finance.approve");
    Ok(ProviderConnectionPage {
        company_id,
        branch_id: backoffice_branch(data),
        connection,
        jobs,
        can_configure_provider: perm_any_of(data, "pos.payments.configure")
            || perm_any_of(&context, "pos.payments.configure")
            || finance,
        can_finance_approve: finance,
        can_approve: perm_any_of(data, "pos.approve") || perm_any_of(&context, "pos.approve"),
    })
}

fn settlement_page_of(body: &str, company: Option<&str>) -> Result<SettlementPage, PosError> {
    let malformed = || PosError::Unavailable("malformed provider settlements".to_owned());
    let root: Value =
        serde_json::from_str(body).map_err(|error| PosError::Unavailable(error.to_string()))?;
    let data = root
        .get("data")
        .ok_or_else(|| PosError::Unavailable("missing data envelope".into()))?;
    if !data.is_object() {
        return Err(malformed());
    }
    let company_id = backoffice_company(data, company)?;
    let connection_version = match data.get("settlementConnection") {
        None | Some(Value::Null) => None,
        Some(raw) => {
            let version = present_minor(raw, &["version"]).ok_or_else(malformed)?;
            if version < 1 {
                return Err(malformed());
            }
            Some(version)
        }
    };
    let rows = data
        .get("settlements")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut settlements = Vec::new();
    for row in rows {
        settlements.push(settlement_of(row).ok_or_else(malformed)?);
    }
    let mut bank_rows = Vec::new();
    match data.get("bankTransactions") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for row in rows {
                bank_rows.push(bank_txn_of(row).ok_or_else(malformed)?);
            }
        }
        Some(_) => return Err(malformed()),
    }
    let context = root.get("context").cloned().unwrap_or(Value::Null);
    Ok(SettlementPage {
        company_id,
        branch_id: backoffice_branch(data),
        connection_version,
        settlements,
        bank_rows,
        can_finance_approve: perm_any_of(data, "finance.approve")
            || perm_any_of(&context, "finance.approve"),
    })
}

fn clean_reason(reason: &str) -> Result<String, PosError> {
    let text = reason.trim();
    if !(3..=1000).contains(&text.chars().count()) {
        return Err(PosError::Invalid(
            "Enter a reason between 3 and 1000 characters.".into(),
        ));
    }
    Ok(text.to_owned())
}

fn clean_id<'a>(value: &'a str, label: &str) -> Result<&'a str, PosError> {
    let text = value.trim();
    if text.is_empty() || text.chars().count() > 200 {
        return Err(PosError::Invalid(label.into()));
    }
    Ok(text)
}

fn clean_version(version: i64) -> Result<(), PosError> {
    if version < 1 || version == i64::MAX {
        return Err(PosError::Invalid("Review the record version.".into()));
    }
    Ok(())
}

fn provider_email_ok(value: &str) -> bool {
    value.chars().count() <= 254
        && !value.bytes().any(|byte| byte <= 0x20)
        && value.matches('@').count() == 1
        && value.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        })
}

fn queued_receipt(body: &str, operation: &str) -> Result<String, PosError> {
    let data = data_of(body)?;
    let bad = || PosError::Unavailable("provider queue receipt mismatch".to_owned());
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if !valid_uuid(id) {
        return Err(bad());
    }
    if data.get("queued").and_then(Value::as_bool) != Some(true) {
        return Err(bad());
    }
    if data.get("operation").and_then(Value::as_str) != Some(operation) {
        return Err(bad());
    }
    if data.get("version").is_some_and(|value| !value.is_null()) {
        return Err(bad());
    }
    Ok(id.to_owned())
}

fn id_receipt(body: &str, id: &str, label: &str) -> Result<(), PosError> {
    let data = data_of(body)?;
    if data.get("id").and_then(Value::as_str) == Some(id) {
        Ok(())
    } else {
        Err(PosError::Unavailable(format!("{label} receipt mismatch")))
    }
}

fn receipt_snapshot_of(raw: &Value) -> Result<ReceiptSnapshot, PosError> {
    let bad = || PosError::Unavailable("malformed receipt snapshot".to_owned());
    if raw.get("schema").and_then(Value::as_i64) != Some(1) {
        return Err(bad());
    }
    let issuer = raw.get("issuer").cloned().unwrap_or(Value::Null);
    let customer = raw.get("customer").cloned().unwrap_or(Value::Null);
    let mut lines = Vec::new();
    for row in rows_of(raw.get("lines"), "lines")? {
        lines.push(ReceiptLine {
            id: req_text(row, "id").unwrap_or_default(),
            name: req_text(row, "name").ok_or_else(bad)?,
            quantity_milli: row.get("quantity_milli").and_then(Value::as_i64).ok_or_else(bad)?,
            subtotal_minor: row.get("subtotal_minor").and_then(Value::as_i64).ok_or_else(bad)?,
            tax_minor: row.get("tax_minor").and_then(Value::as_i64).ok_or_else(bad)?,
            modifiers_json: req_text(row, "modifiers_json").unwrap_or_default(),
            note: req_text(row, "note").unwrap_or_default(),
        });
    }
    let mut payments = Vec::new();
    for row in rows_of(raw.get("payments"), "payments")? {
        payments.push(ReceiptPay {
            method: req_text(row, "method").ok_or_else(bad)?,
            amount_minor: row.get("amount_minor").and_then(Value::as_i64).ok_or_else(bad)?,
            tendered_minor: row.get("tendered_minor").and_then(Value::as_i64),
        });
    }
    Ok(ReceiptSnapshot {
        sale_id: req_text(raw, "saleId").ok_or_else(bad)?,
        number: req_text(raw, "number").ok_or_else(bad)?,
        currency: req_text(raw, "currency").ok_or_else(bad)?,
        business_date: req_text(raw, "businessDate").unwrap_or_default(),
        company_name: req_text(&issuer, "companyName").unwrap_or_default(),
        register_name: req_text(&issuer, "registerName").unwrap_or_default(),
        customer_name: req_text(&customer, "name").unwrap_or_default(),
        customer_phone: req_text(&customer, "phone").unwrap_or_default(),
        customer_email: req_text(&customer, "notification_email").unwrap_or_default(),
        customer_address: receipt_address(&customer),
        lines,
        payments,
        discount_minor: raw.get("discountMinor").and_then(Value::as_i64).ok_or_else(bad)?,
        subtotal_minor: raw.get("subtotalMinor").and_then(Value::as_i64).ok_or_else(bad)?,
        tax_minor: raw.get("taxMinor").and_then(Value::as_i64).ok_or_else(bad)?,
        total_minor: raw.get("totalMinor").and_then(Value::as_i64).ok_or_else(bad)?,
        room_charge: raw.get("roomCharge").is_some_and(Value::is_object),
    })
}

fn receipt_address(customer: &Value) -> String {
    let raw = customer.get("address_json");
    let parsed = match raw {
        Some(Value::String(text)) => serde_json::from_str::<Value>(text).ok(),
        Some(value @ Value::Object(_)) => Some(value.clone()),
        _ => None,
    };
    let Some(address) = parsed else {
        return String::new();
    };
    ["line1", "line2", "city", "region", "postalCode", "countryCode"]
        .iter()
        .filter_map(|key| req_text(&address, key).filter(|value| !value.is_empty()))
        .collect::<Vec<_>>()
        .join(" ")
}

fn flow_person_of(row: &Value) -> Result<FlowPerson, PosError> {
    let bad = || PosError::Unavailable("malformed count workflow person".to_owned());
    Ok(FlowPerson {
        user_id: req_text(row, "userId").filter(|value| !value.is_empty()).ok_or_else(bad)?,
        name: req_text(row, "name").ok_or_else(bad)?,
        team_name: req_text(row, "teamName").unwrap_or_default(),
    })
}

fn flow_view_of(body: &str, id: &str) -> Result<FlowView, PosError> {
    let data = data_of(body)?;
    let bad = || PosError::Unavailable("malformed count workflow".to_owned());
    if data.get("kind").and_then(Value::as_str) != Some("stock_count") {
        return Err(bad());
    }
    if data.get("recordId").and_then(Value::as_str) != Some(id) {
        return Err(bad());
    }
    let record_version = data.get("recordVersion").and_then(Value::as_i64).ok_or_else(bad)?;
    let version = data.get("version").and_then(Value::as_i64).ok_or_else(bad)?;
    if record_version < 1 || version < 0 {
        return Err(bad());
    }
    let mut steps = Vec::new();
    for row in rows_of(data.get("steps"), "steps")? {
        let status = req_text(row, "status").ok_or_else(bad)?;
        if !["current", "upcoming", "recorded"].contains(&status.as_str()) {
            return Err(bad());
        }
        let mut candidates = Vec::new();
        for person in rows_of(row.get("candidates"), "candidates")? {
            candidates.push(flow_person_of(person)?);
        }
        let primary_name = match row.get("primary") {
            None | Some(Value::Null) => String::new(),
            Some(primary) => flow_person_of(primary)?.name,
        };
        steps.push(FlowStep {
            key: req_text(row, "key").filter(|value| !value.is_empty()).ok_or_else(bad)?,
            action: req_text(row, "action").ok_or_else(bad)?,
            status,
            primary_name,
            blocker: req_text(row, "blocker").unwrap_or_default(),
            candidates,
        });
    }
    Ok(FlowView {
        record_id: id.to_owned(),
        record_version,
        version,
        state: req_text(&data, "state").unwrap_or_default(),
        can_manage: req_bool(&data, "canManage").ok_or_else(bad)?,
        steps,
    })
}

fn opt_hit_text(row: &Value, key: &str) -> Result<Option<String>, PosError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.chars().count() <= 256 => {
            Ok(if value.is_empty() {
                None
            } else {
                Some(value.clone())
            })
        }
        _ => Err(PosError::Unavailable("malformed customer".to_owned())),
    }
}

fn customer_hits_of(body: &str) -> Result<Vec<CustomerHit>, PosError> {
    let bad = || PosError::Unavailable("malformed customer".to_owned());
    let data = data_of(body)?;
    let rows = rows_of(Some(&data), "customers")?;
    if rows.len() > 100 {
        return Err(bad());
    }
    let mut out = Vec::new();
    for row in rows {
        let id = req_text(row, "id").filter(|value| {
            !value.is_empty()
                && value.chars().count() <= 200
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
        }).ok_or_else(bad)?;
        let name = req_text(row, "name")
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .ok_or_else(bad)?;
        if req_text(row, "address_json").is_none() {
            return Err(bad());
        }
        let version = row
            .get("version")
            .and_then(Value::as_i64)
            .filter(|value| *value >= 1)
            .ok_or_else(bad)?;
        out.push(CustomerHit {
            id,
            name,
            phone: opt_hit_text(row, "phone")?,
            email: opt_hit_text(row, "notification_email")?,
            version,
        });
    }
    Ok(out)
}

fn pending_page_of(data: &Value) -> Result<PendingPage, PosError> {
    let bad = || PosError::Unavailable("malformed pending transfer".to_owned());
    let mut items = Vec::new();
    for row in rows_of(data.get("payments"), "payments")? {
        if req_text(row, "method").as_deref() != Some("transfer") || req_text(row, "state").as_deref() != Some("pending") {
            continue;
        }
        items.push(PendingTransfer {
            id: req_text(row, "id").filter(|value| !value.is_empty()).ok_or_else(bad)?,
            reference: req_text(row, "reference").unwrap_or_default(),
            amount_minor: row.get("amount_minor").and_then(Value::as_i64).ok_or_else(bad)?,
            sale_id: req_text(row, "sale_id").unwrap_or_default(),
            version: row.get("version").and_then(Value::as_i64).ok_or_else(bad)?,
        });
    }
    let mut evidence = Vec::new();
    if let Some(rows) = data.get("transferEvidence").and_then(Value::as_array) {
        for row in rows {
            evidence.push(BankEvidence {
                id: req_text(row, "id").filter(|value| !value.is_empty()).ok_or_else(bad)?,
                transaction_date: req_text(row, "transaction_date").unwrap_or_default(),
                external_id: req_text(row, "external_id").unwrap_or_default(),
                amount_minor: row.get("amount_minor").and_then(Value::as_i64).ok_or_else(bad)?,
                version: row.get("version").and_then(Value::as_i64).ok_or_else(bad)?,
            });
        }
    }
    Ok(PendingPage {
        items,
        evidence,
        can_verify: perm_of(data, "finance.approve"),
        can_cancel: perm_of(data, "pos.sell"),
    })
}

fn package_of(data: &Value) -> Option<PackageNotice> {
    let access = data.get("purchases")?.get("pos.sales")?;
    Some(PackageNotice {
        new_work: access.get("newWork").and_then(Value::as_bool).unwrap_or(false),
        settle_existing: access.get("settleExisting").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn sales_page_of(
    body: &str,
    company: Option<&str>,
    branch: Option<&str>,
    held: Option<&Context>,
    user: Option<&str>,
) -> Result<SalePage, PosError> {
    let (data, context) = envelope_of(body)?;
    identity_scope_ok(&data, &context, held, user)?;
    if company.is_some() && data.get("companyId").and_then(Value::as_str).is_none() {
        return Err(PosError::Unavailable(
            "workspace company mismatch".to_owned(),
        ));
    }
    scope_ok(&data, company)?;
    branch_slug_scope_ok(&context, branch)?;
    let page = data.get("salesPage");
    if let Some(page) = page {
        let cursor_ok = |key: &str| {
            matches!(
                page.get(key),
                None | Some(Value::Null) | Some(Value::String(_))
            )
        };
        let next_is_string = page.get("nextCursor").is_some_and(Value::is_string);
        let has_more_ok = page
            .get("hasMore")
            .is_none_or(|value| value.as_bool() == Some(next_is_string));
        if !cursor_ok("previousCursor") || !cursor_ok("nextCursor") || !has_more_ok {
            return Err(PosError::Unavailable("malformed sales page".to_owned()));
        }
    }
    let rows = match page {
        Some(page) => rows_of(page.get("items"), "sales")?,
        None => rows_of(data.get("sales"), "sales")?,
    };
    for row in rows {
        let row_bad = |keys: &[&str], want: Option<&str>| {
            want.is_some_and(|want| {
                keys.iter().any(|key| {
                    row.get(*key)
                        .and_then(Value::as_str)
                        .is_some_and(|found| found != want)
                })
            })
        };
        if row_bad(&["company_id", "companyId"], company) {
            return Err(PosError::Unavailable(
                "workspace company mismatch".to_owned(),
            ));
        }
    }
    let items = sales_of(rows)?;
    let mut ids: Vec<&str> = items.iter().map(|sale| sale.id.as_str()).collect();
    if ids.iter().any(|id| id.is_empty()) {
        return Err(PosError::Unavailable("malformed sale row".to_owned()));
    }
    ids.sort_unstable();
    if ids.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(PosError::Unavailable("malformed sale row".to_owned()));
    }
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

fn branch_id_scope_ok(
    data: &Value,
    context: &Value,
    branch: Option<&str>,
    rows: &[Value],
) -> Result<(), PosError> {
    if branch.is_none() {
        return Ok(());
    }
    let bad = || PosError::Unavailable("workspace branch mismatch".to_owned());
    let want = context
        .get("branchId")
        .and_then(Value::as_str)
        .filter(|found| !found.is_empty())
        .ok_or_else(bad)?;
    if data
        .get("branchId")
        .and_then(Value::as_str)
        .is_some_and(|found| found != want)
    {
        return Err(bad());
    }
    for row in rows {
        let foreign = ["branch_id", "branchId"].iter().any(|key| {
            row.get(*key)
                .and_then(Value::as_str)
                .is_some_and(|found| found != want)
        });
        if foreign {
            return Err(bad());
        }
    }
    Ok(())
}

fn shift_scope_ok(rows: &[Value], company: Option<&str>) -> Result<(), PosError> {
    for row in rows {
        let bad = company.is_some_and(|want| {
            ["company_id", "companyId"].iter().any(|key| {
                row.get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|found| found != want)
            })
        });
        if bad {
            return Err(PosError::Unavailable(
                "workspace company mismatch".to_owned(),
            ));
        }
    }
    Ok(())
}

fn shifts_of(rows: &[Value]) -> Result<Vec<Shift>, PosError> {
    rows.iter()
        .map(|row| {
            shift_of(row).ok_or_else(|| PosError::Unavailable("malformed shift row".to_owned()))
        })
        .collect()
}

impl<T: Transport + Send + Sync> PosPort for HttpPosPort<T> {
    fn scope_stamp(&self) -> String {
        let base = if self.context.is_none() && self.context_user.is_none() {
            self.slug.clone()
        } else {
            format!(
                "{}\u{1f}{}",
                self.slug,
                ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref())
            )
        };
        ContextIdentity::stamp_with_selector(&base, &self.send_headers())
    }

    fn list_sales<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, SalePage> {
        Box::pin(async move {
            let suffix = match cursor {
                Some(cursor) if !cursor.is_empty() => {
                    format!("?tab=history&cursor={}", escape(cursor))
                }
                _ => "?tab=history".to_owned(),
            };
            let reply = self.get(&suffix)?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            sales_page_of(
                &reply.body,
                company.as_deref(),
                branch.as_deref(),
                self.context.as_ref(),
                self.context_user.as_deref(),
            )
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
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            sales_page_of(
                &reply.body,
                company.as_deref(),
                branch.as_deref(),
                self.context.as_ref(),
                self.context_user.as_deref(),
            )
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
            let (data, context) = envelope_of(&reply.body)?;
            let raw = data
                .get("sale")
                .ok_or_else(|| PosError::Unavailable("missing sale".to_owned()))?;
            let sale = sale_of(raw)
                .ok_or_else(|| PosError::Unavailable("malformed sale".to_owned()))?;
            if sale.id != id {
                return Err(PosError::Unavailable("sale id mismatch".to_owned()));
            }
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some()
                && data.get("companyId").and_then(Value::as_str).is_none()
            {
                return Err(PosError::Unavailable(
                    "workspace company mismatch".to_owned(),
                ));
            }
            scope_ok(&data, company.as_deref())?;
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            branch_slug_scope_ok(&context, branch.as_deref())?;
            let department = self
                .context
                .as_ref()
                .and_then(|context| context.department())
                .map(|department| department.to_owned());
            department_slug_scope_ok(&context, department.as_deref())?;
            identity_scope_ok(
                &data,
                &context,
                self.context.as_ref(),
                self.context_user.as_deref(),
            )?;
            Ok(Some(sale))
        })
    }

    fn list_shifts<'a>(&'a self) -> Fut<'a, ShiftPage> {
        Box::pin(async move {
            let reply = self.get("?tab=shifts")?;
            let (data, context) = envelope_of(&reply.body)?;
            identity_scope_ok(
                &data,
                &context,
                self.context.as_ref(),
                self.context_user.as_deref(),
            )?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some()
                && data.get("companyId").and_then(Value::as_str).is_none()
            {
                return Err(PosError::Unavailable(
                    "workspace company mismatch".to_owned(),
                ));
            }
            scope_ok(&data, company.as_deref())?;
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            branch_slug_scope_ok(&context, branch.as_deref())?;
            let rows = rows_of(data.get("shifts"), "shifts")?;
            shift_scope_ok(rows, company.as_deref())?;
            branch_id_scope_ok(&data, &context, branch.as_deref(), rows)?;
            let registers: &[Value] = match data.get("registers").and_then(Value::as_array) {
                Some(rows) => rows.as_slice(),
                None => &[],
            };
            branch_id_scope_ok(&data, &context, branch.as_deref(), registers)?;
            let items = shifts_of(rows)?;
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
            let (data, context) = envelope_of(&reply.body)?;
            identity_scope_ok(
                &data,
                &context,
                self.context.as_ref(),
                self.context_user.as_deref(),
            )?;
            let rows = rows_of(data.get("shifts"), "shifts")?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some()
                && data.get("companyId").and_then(Value::as_str).is_none()
            {
                return Err(PosError::Unavailable(
                    "workspace company mismatch".to_owned(),
                ));
            }
            scope_ok(&data, company.as_deref())?;
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            branch_slug_scope_ok(&context, branch.as_deref())?;
            shift_scope_ok(rows, company.as_deref())?;
            branch_id_scope_ok(&data, &context, branch.as_deref(), rows)?;
            let items = shifts_of(rows)?;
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
            let (data, context) = envelope_of(&reply.body)?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some()
                && data.get("companyId").and_then(Value::as_str).is_none()
            {
                return Err(PosError::Unavailable(
                    "workspace company mismatch".to_owned(),
                ));
            }
            scope_ok(&data, company.as_deref())?;
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            branch_slug_scope_ok(&context, branch.as_deref())?;
            let department = self
                .context
                .as_ref()
                .and_then(|context| context.department())
                .map(|department| department.to_owned());
            department_slug_scope_ok(&context, department.as_deref())?;
            identity_scope_ok(
                &data,
                &context,
                self.context.as_ref(),
                self.context_user.as_deref(),
            )?;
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
            let (data, context) = envelope_of(&reply.body)?;
            let raw = data
                .get("sale")
                .ok_or_else(|| PosError::Unavailable("missing sale".to_owned()))?;
            let sale = sale_of(raw)
                .ok_or_else(|| PosError::Unavailable("malformed sale".to_owned()))?;
            if sale.id != id {
                return Err(PosError::Unavailable("sale id mismatch".to_owned()));
            }
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some()
                && data.get("companyId").and_then(Value::as_str).is_none()
            {
                return Err(PosError::Unavailable(
                    "workspace company mismatch".to_owned(),
                ));
            }
            scope_ok(&data, company.as_deref())?;
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            branch_slug_scope_ok(&context, branch.as_deref())?;
            let department = self
                .context
                .as_ref()
                .and_then(|context| context.department())
                .map(|department| department.to_owned());
            department_slug_scope_ok(&context, department.as_deref())?;
            identity_scope_ok(
                &data,
                &context,
                self.context.as_ref(),
                self.context_user.as_deref(),
            )?;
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
            let can_read = perm_of(&data, "pos.read");
            let can_approve = perm_of(&data, "pos.approve");
            let room_charge_enabled = room_charge_enabled_of(&data);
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
                can_read,
                can_approve,
                room_charge_enabled,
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

    fn add_line_with_modifiers<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        product: &'a str,
        quantity_milli: i64,
        discount_minor: i64,
        note: &'a str,
        modifiers: &'a [ModifierSelection],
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
            let selections = modifier_selections_value(modifiers)?;
            let mut body = serde_json::json!({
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
            let mut parts: Vec<&str> = vec![
                sale,
                &version_text,
                product,
                &quantity_text,
                &discount_text,
                note,
            ];
            if !modifiers.is_empty() {
                body["modifierSelections"] = selections.clone();
            }
            let selections_text = selections.to_string();
            if !modifiers.is_empty() {
                parts.push(&selections_text);
            }
            let key = command_key("pos.sale.add", &parts);
            let reply = self.post_cmd("sale.add", &body, &key)?;
            sale_receipt(&reply.body, sale, version)?;
            Ok(())
        })
    }

    fn update_line<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        line: &'a str,
        quantity_milli: i64,
        discount_minor: i64,
        note: &'a str,
        modifiers: Option<&'a [ModifierSelection]>,
        expected_price_minor: Option<i64>,
        expected_catalog_version: Option<i64>,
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
            if note.chars().count() > 500 {
                return Err(PosError::Invalid("Review the line note.".into()));
            }
            let selections = match modifiers {
                Some(rows) => Some(modifier_selections_value(rows)?),
                None => None,
            };
            if modifiers.is_some() {
                match expected_price_minor {
                    None => {
                        return Err(PosError::Invalid(
                            "Review the current catalogue before changing options.".into(),
                        ));
                    }
                    Some(price) if !(0..=99_999_999_999).contains(&price) => {
                        return Err(PosError::Invalid(
                            "Enter a valid POS money amount.".into(),
                        ));
                    }
                    Some(_) => {}
                }
                if !expected_catalog_version.is_some_and(|found| found >= 1) {
                    return Err(PosError::Invalid(
                        "Review the current catalogue before changing options.".into(),
                    ));
                }
            }
            let mut body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "lineId": line,
                "quantityMilli": quantity_milli,
                "discountMinor": discount_minor,
                "note": note
            });
            let version_text = version.to_string();
            let quantity_text = quantity_milli.to_string();
            let discount_text = discount_minor.to_string();
            let selections_text = selections.as_ref().map(Value::to_string);
            let price_text = match (modifiers, expected_price_minor) {
                (Some(_), Some(price)) => price.to_string(),
                _ => String::new(),
            };
            let catalog_text = match (modifiers, expected_catalog_version) {
                (Some(_), Some(found)) => found.to_string(),
                _ => String::new(),
            };
            let mut parts: Vec<&str> = vec![
                sale,
                line,
                &version_text,
                &quantity_text,
                &discount_text,
                note,
            ];
            if let (Some(rows), Some(text)) = (&selections, &selections_text) {
                body["modifierSelections"] = rows.clone();
                parts.push(text);
                if let (Some(price), Some(catalog)) =
                    (expected_price_minor, expected_catalog_version)
                {
                    body["expectedPriceMinor"] = Value::from(price);
                    body["expectedCatalogVersion"] = Value::from(catalog);
                    parts.push(&price_text);
                    parts.push(&catalog_text);
                }
            }
            let key = command_key("pos.sale.update_line", &parts);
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
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let reply = self.post_cmd("sale.complete", &body, &key)?;
            complete_receipt(&reply.body, sale, version, company.as_deref())?;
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

    fn split_sale_line<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        line: &'a str,
        quantity_milli: i64,
    ) -> Fut<'a, String> {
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
                return Err(PosError::Invalid("Review the split quantity.".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "lineId": line,
                "quantityMilli": quantity_milli
            });
            let version_text = version.to_string();
            let quantity_text = quantity_milli.to_string();
            let key = command_key(
                "pos.sale.split",
                &[sale, &version_text, line, &quantity_text],
            );
            let reply = self.post_cmd("sale.split", &body, &key)?;
            split_receipt(&reply.body, sale)
        })
    }
    fn merge_sale<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        target: &'a str,
        target_version: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if target.is_empty() {
                return Err(PosError::Invalid("target sale id is required".into()));
            }
            if target == sale {
                return Err(PosError::Invalid("Select a different bill.".into()));
            }
            if version < 1 || target_version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "targetId": target,
                "targetVersion": target_version
            });
            let version_text = version.to_string();
            let target_version_text = target_version.to_string();
            let key = command_key(
                "pos.sale.merge",
                &[sale, &version_text, target, &target_version_text],
            );
            let reply = self.post_cmd("sale.merge", &body, &key)?;
            sale_receipt(&reply.body, sale, version)
        })
    }
    fn set_sale_customer<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        party: Option<&'a str>,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            let party = match party {
                Some(value) => {
                    let trimmed = value.trim();
                    if trimmed.is_empty() || trimmed.chars().count() > 128 {
                        return Err(PosError::Invalid(
                            "Enter the customer reference.".into(),
                        ));
                    }
                    Some(trimmed)
                }
                None => None,
            };
            let mut body = serde_json::json!({
                "id": sale,
                "expectedVersion": version
            });
            if let Some(value) = party {
                body["partyId"] = serde_json::Value::String(value.to_owned());
            }
            let version_text = version.to_string();
            let key = command_key(
                "pos.sale.customer",
                &[sale, &version_text, party.unwrap_or_default()],
            );
            let reply = self.post_cmd("sale.customer", &body, &key)?;
            sale_receipt(&reply.body, sale, version)
        })
    }
    fn create_customer<'a>(&'a self, input: &'a CustomerCreate) -> Fut<'a, String> {
        Box::pin(async move {
            let name = input.name.trim();
            if name.is_empty() || name.chars().count() > 200 {
                return Err(PosError::Invalid("Review the customer details.".into()));
            }
            let phone = input.phone.trim();
            if phone.chars().count() > 50 {
                return Err(PosError::Invalid("Review the customer details.".into()));
            }
            let email = input.email.as_str();
            if !email.is_empty() && !customer_email_ok(email) {
                return Err(PosError::Invalid("Review the customer details.".into()));
            }
            let mut key_parts = vec![name, phone, email];
            let address = match &input.address {
                Some(value) => {
                    let line1 = value.line1.trim();
                    let city = value.city.trim();
                    let postal_code = value.postal_code.trim();
                    if line1.chars().count() > 200
                        || city.chars().count() > 100
                        || postal_code.chars().count() > 30
                    {
                        return Err(PosError::Invalid(
                            "Review the customer address.".into(),
                        ));
                    }
                    key_parts.extend([line1, city, postal_code, "1"]);
                    serde_json::json!({
                        "line1": line1,
                        "city": city,
                        "postalCode": postal_code,
                        "countryCode": "TH"
                    })
                }
                None => {
                    key_parts.extend(["", "", "", "0"]);
                    Value::Null
                }
            };
            let body = serde_json::json!({
                "name": name,
                "phone": phone,
                "email": email,
                "address": address
            });
            let key = command_key("pos.customer.create", &key_parts);
            let reply = self.post_cmd("customer.create", &body, &key)?;
            customer_created_receipt(&reply.body, name)
        })
    }
    fn search_customers<'a>(&'a self, query: &'a str) -> Fut<'a, Vec<CustomerHit>> {
        Box::pin(async move {
            let query = query.trim();
            if query.chars().count() > 100 {
                return Err(PosError::Invalid("Review the customer search.".into()));
            }
            let suffix = if query.is_empty() {
                String::new()
            } else {
                format!("?q={}", escape(query))
            };
            let reply = self.get_customers(&suffix)?;
            customer_hits_of(&reply.body)
        })
    }
    fn discount_sale<'a>(&'a self, sale: &'a str, version: i64, amount_minor: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            if !(0..=99_999_999_999).contains(&amount_minor) {
                return Err(PosError::Invalid("Review the bill discount.".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "amountMinor": amount_minor
            });
            let version_text = version.to_string();
            let amount_text = amount_minor.to_string();
            let key = command_key("pos.sale.discount", &[sale, &version_text, &amount_text]);
            let reply = self.post_cmd("sale.discount", &body, &key)?;
            sale_receipt(&reply.body, sale, version)?;
            Ok(())
        })
    }

    fn approve_sale_discount<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            let reason = clean_reason(reason)?;
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "reason": reason
            });
            let version_text = version.to_string();
            let key = command_key("pos.sale.approve_discount", &[sale, &version_text, &reason]);
            let reply = self.post_cmd("sale.approve_discount", &body, &key)?;
            discount_approve_receipt(&reply.body, sale)?;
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
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let reply = self.post_cmd("payment.create", &body, &key)?;
            payment_receipt(&reply.body, sale, version, company.as_deref())?;
            Ok(())
        })
    }

    fn record_payment<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        method: &'a str,
        amount_minor: i64,
        reference: &'a str,
        payer_email: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            if version < 1 {
                return Err(PosError::Invalid("ticket version is required".into()));
            }
            if !matches!(method, "transfer" | "edc" | "stripe_card" | "stripe_promptpay") {
                return Err(PosError::Invalid("Choose a payment method.".into()));
            }
            if !(1..=99_999_999_999).contains(&amount_minor) {
                return Err(PosError::Invalid("Review the payment amount.".into()));
            }
            let reference = reference.trim();
            if matches!(method, "transfer" | "edc") && reference.chars().count() < 2 {
                return Err(PosError::Invalid("Enter the payment reference.".into()));
            }
            let payer_email = payer_email.trim();
            if method == "stripe_promptpay"
                && !(payer_email.len() >= 3 && payer_email.contains('@'))
            {
                return Err(PosError::Invalid("Enter the payer email for PromptPay.".into()));
            }
            let body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "method": method,
                "amountMinor": amount_minor,
                "tenderedMinor": amount_minor,
                "reference": reference,
                "payerEmail": payer_email
            });
            let version_text = version.to_string();
            let amount_text = amount_minor.to_string();
            let key = command_key(
                "pos.payment.create",
                &[sale, method, &version_text, &amount_text, reference, payer_email],
            );
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let reply = self.post_cmd("payment.create", &body, &key)?;
            payment_receipt(&reply.body, sale, version, company.as_deref())?;
            Ok(())
        })
    }

    fn retry_payment<'a>(
        &'a self,
        payment: &'a str,
        version: i64,
        payer_email: Option<&'a str>,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if payment.is_empty() || version < 1 {
                return Err(PosError::Invalid("Review the payment.".into()));
            }
            let payer_email = payer_email
                .map(|email| email.trim())
                .filter(|email| !email.is_empty());
            if payer_email.is_some_and(|email| !provider_email_ok(email)) {
                return Err(PosError::Invalid("Enter a valid payer email.".into()));
            }
            let mut body = serde_json::json!({
                "id": payment,
                "expectedVersion": version
            });
            if let Some(email) = payer_email {
                body["payerEmail"] = Value::String(email.to_owned());
            }
            let version_text = version.to_string();
            let key = command_key(
                "pos.payment.retry",
                &[payment, &version_text, payer_email.unwrap_or("")],
            );
            let reply = self.post_cmd("payment.retry", &body, &key)?;
            stripe_payment_receipt(&reply.body, payment, version, "payment.retry")
        })
    }

    fn cancel_payment<'a>(&'a self, payment: &'a str, version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            if payment.is_empty() || version < 1 {
                return Err(PosError::Invalid("Review the payment.".into()));
            }
            let body = serde_json::json!({
                "id": payment,
                "expectedVersion": version
            });
            let version_text = version.to_string();
            let key = command_key("pos.payment.cancel", &[payment, &version_text]);
            let reply = self.post_cmd("payment.cancel", &body, &key)?;
            stripe_payment_receipt(&reply.body, payment, version, "payment.cancel")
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

    fn request_advance_refund<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        reason: &'a str,
        amount_minor: i64,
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
            if !(1..=999_999_999).contains(&amount_minor) {
                return Err(PosError::Invalid("Review the advance refund amount.".into()));
            }
            if nonce.is_empty() || nonce.bytes().any(|byte| byte <= b' ' || byte == 0x7f) {
                return Err(PosError::Invalid("Review the return reference.".into()));
            }
            let mut body = serde_json::json!({
                "id": sale,
                "expectedVersion": version,
                "reason": reason,
                "lines": [],
                "amountMinor": amount_minor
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
            let (data, context) = envelope_of(&reply.body)?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some()
                && data.get("companyId").and_then(Value::as_str).is_none()
            {
                return Err(PosError::Unavailable(
                    "workspace company mismatch".to_owned(),
                ));
            }
            scope_ok(&data, company.as_deref())?;
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            branch_slug_scope_ok(&context, branch.as_deref())?;
            let department = self
                .context
                .as_ref()
                .and_then(|context| context.department())
                .map(|department| department.to_owned());
            department_slug_scope_ok(&context, department.as_deref())?;
            identity_scope_ok(
                &data,
                &context,
                self.context.as_ref(),
                self.context_user.as_deref(),
            )?;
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
            validate_receipt_scope(&reply.body, &[
                ("companyId", self.context.as_ref().map(Context::company)),
                ("userId", self.context_user.as_deref()),
            ])?;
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

    fn close_shift<'a>(
        &'a self,
        id: &'a str,
        version: i64,
        counted_minor: i64,
        denominations: &'a [(i64, i64)],
    ) -> Fut<'a, ()> {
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
            let invalid = || PosError::Invalid("Review the counted denominations.".into());
            let mut merged: BTreeMap<i64, i64> = BTreeMap::new();
            let mut counted_total = 0i64;
            for (denomination, quantity) in denominations {
                if !SHIFT_DENOMINATIONS.contains(denomination)
                    || !(0..=100_000).contains(quantity)
                {
                    return Err(invalid());
                }
                let line = denomination
                    .checked_mul(*quantity)
                    .ok_or_else(invalid)?;
                counted_total = counted_total.checked_add(line).ok_or_else(invalid)?;
                let total = merged.entry(*denomination).or_insert(0);
                *total = total.checked_add(*quantity).ok_or_else(invalid)?;
                if *total > 100_000 {
                    return Err(invalid());
                }
            }
            if !denominations.is_empty() && counted_total != counted_minor {
                return Err(PosError::Invalid(
                    "Denomination counts must match the counted amount.".into(),
                ));
            }
            let mut body = serde_json::json!({
                "id": id,
                "expectedVersion": version,
                "countedMinor": counted_minor
            });
            if !merged.is_empty() {
                let counts: serde_json::Map<String, Value> = merged
                    .iter()
                    .map(|(denomination, quantity)| {
                        (denomination.to_string(), serde_json::json!(quantity))
                    })
                    .collect();
                if let Some(object) = body.as_object_mut() {
                    object.insert("denominations".to_owned(), Value::Object(counts));
                }
            }
            let version_text = version.to_string();
            let counted_text = counted_minor.to_string();
            let key = if merged.is_empty() {
                command_key("pos.shift.close", &[id, &version_text, &counted_text])
            } else {
                let canonical = merged
                    .iter()
                    .map(|(denomination, quantity)| format!("{denomination}:{quantity}"))
                    .collect::<Vec<_>>()
                    .join(",");
                command_key(
                    "pos.shift.close",
                    &[id, &version_text, &counted_text, &canonical],
                )
            };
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
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            closes_page_of(&reply.body, company.as_deref(), branch.as_deref())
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
            validate_receipt_scope(&reply.body, &[
                ("companyId", self.context.as_ref().map(Context::company)),
                ("userId", self.context_user.as_deref()),
                ("branchId", Some(branch)),
                ("businessDate", Some(date)),
            ])?;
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
            let registers = match &edit.register_ids {
                None => "\u{1}".to_owned(),
                Some(ids) => ids.join(","),
            };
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

    fn save_settings<'a>(&'a self, save: &'a SettingsSave) -> Fut<'a, ()> {
        Box::pin(async move {
            let currency = save.currency.trim();
            let timezone = save.timezone.trim();
            if currency.chars().count() != 3
                || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
                || timezone.is_empty()
                || timezone.chars().count() > 100
                || !(0..=10000).contains(&save.cashier_discount_bps)
                || save.expected_version < 0
                || save.expected_version == i64::MAX
            {
                return Err(PosError::Invalid("Review the POS settings.".into()));
            }
            let accounts = settings_accounts_value(save)?;
            let body = serde_json::json!({
                "enabled": save.enabled,
                "currency": currency,
                "timezone": timezone,
                "cashierDiscountBps": save.cashier_discount_bps,
                "accounts": accounts,
                "expectedVersion": save.expected_version
            });
            let enabled_text = save.enabled.to_string();
            let bps_text = save.cashier_discount_bps.to_string();
            let version_text = save.expected_version.to_string();
            let accounts_text = body["accounts"].to_string();
            let key = command_key(
                "pos.settings.save",
                &[
                    &enabled_text,
                    currency,
                    timezone,
                    &bps_text,
                    &accounts_text,
                    &version_text,
                ],
            );
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let reply = self.post_cmd("settings.save", &body, &key)?;
            settings_save_receipt(&reply.body, company.as_deref(), save.expected_version)
        })
    }

    fn get_startup<'a>(&'a self) -> Fut<'a, StartupPage> {
        Box::pin(async move {
            let reply = self.get_startup_reply()?;
            let page = startup_page_of(&reply.body)?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some_and(|want| page.prerequisites.company_id != want) {
                return Err(PosError::Unavailable("startup company mismatch".to_owned()));
            }
            Ok(page)
        })
    }

    fn product_entry_choices<'a>(&'a self) -> Fut<'a, Vec<ProductEntryChoice>> {
        Box::pin(async move {
            let reply = self.get_product_entry()?;
            let data = data_of(&reply.body)?;
            product_entry_choices_of(&data).ok_or_else(|| {
                PosError::Unavailable("malformed product entry choices".to_owned())
            })
        })
    }

    fn create_startup<'a>(&'a self, kind: &'a str, body: &'a Value) -> Fut<'a, String> {
        Box::pin(async move {
            let known = ["charts", "accounts", "periods", "rates", "mapping", "warehouses", "products"];
            if !known.contains(&kind) {
                return Err(PosError::Invalid("Choose a startup reference to create.".into()));
            }
            if !body.is_object() {
                return Err(PosError::Invalid("Review the startup details.".into()));
            }
            let key = command_key("pos.startup.create", &[kind, &body.to_string()]);
            let reply = self.post_startup(kind, body, &key)?;
            created_id(&reply.body, "startup")
        })
    }

    fn bootstrap_settings<'a>(&'a self, setup: &'a BootstrapSetup) -> Fut<'a, String> {
        Box::pin(async move {
            if !matches!(setup.mode.as_str(), "retail" | "restaurant") {
                return Err(PosError::Invalid("Review the retail setup choices.".into()));
            }
            for value in [&setup.register_id, &setup.warehouse_id, &setup.bank_account_id] {
                if value.as_deref().is_some_and(|id| id.is_empty()) {
                    return Err(PosError::Invalid("Choose an actual setup reference.".into()));
                }
            }
            let register_name = match &setup.register_name {
                Some(value) => {
                    let trimmed = value.trim();
                    if trimmed.is_empty() || trimmed.chars().count() > 200 {
                        return Err(PosError::Invalid("Review the retail setup choices.".into()));
                    }
                    Some(trimmed)
                }
                None => None,
            };
            let mut body = serde_json::json!({"mode": setup.mode});
            if let Some(value) = &setup.register_id {
                body["registerId"] = Value::String(value.clone());
            }
            if let Some(value) = &setup.warehouse_id {
                body["warehouseId"] = Value::String(value.clone());
            }
            if let Some(value) = &setup.bank_account_id {
                body["bankAccountId"] = Value::String(value.clone());
            }
            if let Some(value) = register_name {
                body["registerName"] = Value::String(value.to_owned());
            }
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned())
                .unwrap_or_default();
            let assignment = self
                .context
                .as_ref()
                .map(|context| context.assignment().to_owned())
                .unwrap_or_default();
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|value| value.to_owned())
                .unwrap_or_default();
            let user = self.context_user.clone().unwrap_or_default();
            if company.trim().is_empty() || assignment.trim().is_empty() || user.trim().is_empty() {
                return Err(PosError::Invalid(
                    "POS setup needs a signed-in Company, role and user.".into(),
                ));
            }
            let key = command_key(
                "pos.settings.bootstrap",
                &[
                    &company,
                    &assignment,
                    &branch,
                    &user,
                    setup.register_id.as_deref().unwrap_or_default(),
                    setup.warehouse_id.as_deref().unwrap_or_default(),
                    setup.bank_account_id.as_deref().unwrap_or_default(),
                    &setup.mode,
                    register_name.unwrap_or_default(),
                ],
            );
            let reply = self.post_cmd("settings.bootstrap", &body, &key)?;
            bootstrap_receipt(&reply.body, setup, &company)
        })
    }

    fn get_initial_stock<'a>(
        &'a self,
        warehouse: Option<&'a str>,
        product: Option<&'a str>,
        date: Option<&'a str>,
    ) -> Fut<'a, InitialPage> {
        Box::pin(async move {
            let mut parts: Vec<String> = Vec::new();
            if let Some(value) = warehouse {
                if value.is_empty() {
                    return Err(PosError::Invalid("Choose a warehouse.".into()));
                }
                parts.push(format!("warehouseId={}", escape(value)));
            }
            if let Some(value) = product {
                if value.is_empty() {
                    return Err(PosError::Invalid("Choose a stock item.".into()));
                }
                parts.push(format!("productId={}", escape(value)));
            }
            if let Some(value) = date {
                if !valid_business_date(value) {
                    return Err(PosError::Invalid("Use a valid count date.".into()));
                }
                parts.push(format!("countDate={}", escape(value)));
            }
            let suffix = if parts.is_empty() {
                String::new()
            } else {
                format!("?{}", parts.join("&"))
            };
            let reply = self.get_initial_reply(&suffix)?;
            let page = initial_page_of(&reply.body)?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some_and(|want| page.company_id != want) {
                return Err(PosError::Unavailable("workspace company mismatch".to_owned()));
            }
            Ok(page)
        })
    }

    fn get_initial_record<'a>(&'a self, id: &'a str) -> Fut<'a, InitialPage> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PosError::Invalid("count id is required".into()));
            }
            let reply = self.get_initial_reply(&format!("/{}", escape(id)))?;
            let page = initial_page_of(&reply.body)?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some_and(|want| page.company_id != want) {
                return Err(PosError::Unavailable("workspace company mismatch".to_owned()));
            }
            match &page.record {
                Some(record) if record.id == id => Ok(page),
                _ => Err(PosError::Unavailable("initial count mismatch".to_owned())),
            }
        })
    }

    fn create_initial_stock<'a>(&'a self, body: &'a Value) -> Fut<'a, String> {
        Box::pin(async move {
            if !body.is_object() {
                return Err(PosError::Invalid("Review the count details.".into()));
            }
            let key = command_key("pos.initial.create", &[&body.to_string()]);
            let reply = self.post_initial("", body, &key)?;
            created_id(&reply.body, "initial count")
        })
    }

    fn transition_initial_stock<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        version: i64,
        reason: &'a str,
        attachments: &'a [String],
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let known = ["submit", "approve", "post", "reject", "cancel"];
            if !known.contains(&action) {
                return Err(PosError::Invalid("Choose a count decision.".into()));
            }
            if id.is_empty() || version < 1 {
                return Err(PosError::Invalid("Review the count.".into()));
            }
            let trimmed = reason.trim();
            if action != "submit" && (trimmed.chars().count() < 3 || trimmed.chars().count() > 2000) {
                return Err(PosError::Invalid("Enter a decision reason of 3 to 2000 characters.".into()));
            }
            if attachments.len() > 10
                || attachments.iter().any(|value| {
                    value.is_empty() || value.contains(',') || value.chars().any(char::is_control)
                })
            {
                return Err(PosError::Invalid("Review the evidence attachments.".into()));
            }
            let mut body = serde_json::json!({"expectedVersion": version});
            if trimmed.chars().count() >= 3 {
                body["reason"] = Value::String(trimmed.to_owned());
            }
            if !attachments.is_empty() {
                body["attachmentSetIds"] = serde_json::json!(attachments);
            }
            let joined = attachments.join(",");
            let key = command_key("pos.initial.transition", &[id, action, &version.to_string(), trimmed, &joined]);
            let reply = self.post_initial(&format!("/{}/{}", escape(id), escape(action)), &body, &key)?;
            let data = data_of(&reply.body)?;
            if data.get("id").and_then(Value::as_str) == Some(id)
                && data.get("version").and_then(Value::as_i64) == Some(version.checked_add(1).unwrap_or(-1))
            {
                Ok(())
            } else {
                Err(PosError::Unavailable("initial count receipt mismatch".to_owned()))
            }
        })
    }

    fn get_initial_flow<'a>(&'a self, id: &'a str) -> Fut<'a, Option<FlowView>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PosError::Invalid("count id is required".into()));
            }
            match self.get_initial_reply(&format!("/{}/flow", escape(id))) {
                Ok(reply) => Ok(Some(flow_view_of(&reply.body, id)?)),
                Err(PosError::NotFound) => Ok(None),
                Err(error) => Err(error),
            }
        })
    }

    fn assign_initial_flow<'a>(
        &'a self,
        id: &'a str,
        step: &'a str,
        user: &'a str,
        expected_version: i64,
        record_version: i64,
        reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let trimmed = reason.trim();
            let step_len = step.chars().count();
            let user_len = user.trim().chars().count();
            if id.is_empty()
                || !(1..=100).contains(&step_len)
                || !(1..=180).contains(&user_len)
                || expected_version < 0
                || record_version < 1
                || trimmed.chars().count() < 3
                || trimmed.chars().count() > 2000
            {
                return Err(PosError::Invalid("Review the workflow assignment.".into()));
            }
            let body = serde_json::json!({"stepKey": step, "userId": user.trim(), "expectedVersion": expected_version, "recordVersion": record_version, "reason": trimmed, "saveDefault": false});
            let key = command_key(
                "pos.initial.flow",
                &[id, step, user.trim(), &expected_version.to_string(), &record_version.to_string(), trimmed],
            );
            let reply = self.post_initial(&format!("/{}/flow", escape(id)), &body, &key)?;
            let data = data_of(&reply.body)?;
            if data.get("id").and_then(Value::as_str) == Some(id)
                && data.get("version").and_then(Value::as_i64).is_some_and(|value| value >= 1)
            {
                Ok(())
            } else {
                Err(PosError::Unavailable("count workflow receipt mismatch".to_owned()))
            }
        })
    }

    fn list_room_charge_reviews<'a>(
        &'a self,
        property: Option<&'a str>,
    ) -> Fut<'a, Vec<RoomChargeReview>> {
        Box::pin(async move {
            let suffix = match property {
                Some(value) if !value.is_empty() => format!("?property={}", escape(value)),
                _ => String::new(),
            };
            let reply = self.get_room_reply(&suffix)?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let wanted = property.filter(|value| !value.is_empty());
            room_rows_of(&reply.body, company.as_deref(), wanted)
        })
    }

    fn review_room_charge<'a>(
        &'a self,
        operation: &'a str,
        id: &'a str,
        version: i64,
        reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let known = [
                "room_charge_reversal.approve_pos",
                "room_charge_reversal.reject_pos",
                "room_charge_reversal.approve_pms",
                "room_charge_reversal.reject_pms",
            ];
            if !known.contains(&operation) {
                return Err(PosError::Invalid("Choose a room-charge review.".into()));
            }
            let trimmed = reason.trim();
            if id.is_empty() || version < 1 || trimmed.chars().count() < 3 || trimmed.chars().count() > 1000 {
                return Err(PosError::Invalid("Enter a review reason of 3 to 1000 characters.".into()));
            }
            let body = serde_json::json!({"id": id, "expectedVersion": version, "reason": trimmed});
            let key = command_key("pos.room_review", &[operation, id, &version.to_string(), trimmed]);
            let reply = self.post_cmd(operation, &body, &key)?;
            room_receipt(&reply.body, operation, id, version)
        })
    }

    fn submit_room_charge<'a>(
        &'a self,
        request: &'a RoomChargeSubmit,
    ) -> Fut<'a, RoomChargeSubmitReply> {
        Box::pin(async move { self.submit_room_charge_wire(request, None) })
    }

    fn submit_room_charge_with_operation<'a>(
        &'a self,
        request: &'a RoomChargeSubmit,
        sale_operation_id: Option<&'a str>,
    ) -> Fut<'a, RoomChargeSubmitReply> {
        Box::pin(async move {
            self.submit_room_charge_wire(request, sale_operation_id)
        })
    }

    fn pair_status<'a>(&'a self, pair_id: &'a str, command_id: &'a str) -> Fut<'a, PairStatus> {
        Box::pin(async move {
            if !pair_text(pair_id) || !pair_text(command_id) {
                return Err(PosError::Invalid(
                    "Review the room charge and try again.".into(),
                ));
            }
            self.pair_status_wire(pair_id, command_id)
        })
    }

    fn get_receipt<'a>(&'a self, sale: &'a str) -> Fut<'a, Option<ReceiptSnapshot>> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            let reply = self.get_front(&format!("?sale={}", escape(sale)))?;
            let (data, context) = envelope_of(&reply.body)?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some()
                && data.get("companyId").and_then(Value::as_str).is_none()
            {
                return Err(PosError::Unavailable(
                    "workspace company mismatch".to_owned(),
                ));
            }
            scope_ok(&data, company.as_deref())?;
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            branch_slug_scope_ok(&context, branch.as_deref())?;
            let department = self
                .context
                .as_ref()
                .and_then(|context| context.department())
                .map(|department| department.to_owned());
            department_slug_scope_ok(&context, department.as_deref())?;
            identity_scope_ok(
                &data,
                &context,
                self.context.as_ref(),
                self.context_user.as_deref(),
            )?;
            if !perm_of(&data, "pos.sell") && !perm_of(&data, "pos.read") {
                return Ok(None);
            }
            match data.get("receipt") {
                None | Some(Value::Null) => Ok(None),
                Some(raw) => {
                    let snapshot = receipt_snapshot_of(raw)?;
                    if snapshot.sale_id != sale {
                        return Err(PosError::Unavailable("receipt sale mismatch".to_owned()));
                    }
                    Ok(Some(snapshot))
                }
            }
        })
    }

    fn get_cashier_record<'a>(
        &'a self,
        app: &'a str,
        kind: &'a str,
        section: &'a str,
        id: &'a str,
    ) -> Fut<'a, Option<CashierRecord>> {
        Box::pin(async move {
            let target = cashier_record_target(app, kind, section)?;
            if id.is_empty() {
                return Err(PosError::Invalid("cashier record id is required".into()));
            }
            match target {
                CashierRecordTarget::Sale => {
                    let Some(ticket) = self.get_ticket(id).await? else {
                        return Ok(None);
                    };
                    if !ticket.can_sell && !ticket.can_read {
                        return Ok(None);
                    }
                    Ok(Some(CashierRecord::Sale(ticket)))
                }
                CashierRecordTarget::Shift => {
                    Ok(self.get_shift(id).await?.map(CashierRecord::Shift))
                }
                CashierRecordTarget::Receipt => {
                    Ok(self.get_receipt(id).await?.map(CashierRecord::Receipt))
                }
                CashierRecordTarget::DayReport => {
                    let closes = self.list_day_closes().await?;
                    let Some(close) =
                        closes.items.iter().find(|row| row.id == id).cloned()
                    else {
                        if closes.items.len() >= 90 {
                            return Err(PosError::Unavailable(
                                "day close beyond the newest 90 closes".to_owned(),
                            ));
                        }
                        return Ok(None);
                    };
                    let report = self
                        .get_day_report(&close.branch_id, &close.business_date)
                        .await?;
                    if report.as_ref().is_some_and(|found| {
                        !(close.company_id == found.company_id
                            && close.branch_id == found.branch_id
                            && close.business_date == found.business_date)
                    }) {
                        return Ok(None);
                    }
                    Ok(Some(CashierRecord::DayReport(close, report)))
                }
                CashierRecordTarget::InitialStock => Ok(Some(CashierRecord::InitialStock(
                    self.get_initial_record(id).await?,
                ))),
            }
        })
    }

    fn get_housekeeping_record<'a>(
        &'a self,
        app: &'a str,
        branch: &'a str,
        department: &'a str,
        kind: &'a str,
        section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<HousekeepingRecord>> {
        Box::pin(async move {
            let target = housekeeping_record_target(app, branch, department, kind, section)?;
            match target {}
        })
    }

    fn get_front_desk_record<'a>(
        &'a self,
        app: &'a str,
        kind: &'a str,
        section: &'a str,
        id: &'a str,
    ) -> Fut<'a, Option<FrontDeskRecord>> {
        Box::pin(async move {
            let target = front_desk_record_target(app, kind, section)?;
            if id.is_empty() {
                return Err(PosError::Invalid("front-desk record id is required".into()));
            }
            let record = self.get_cashier_record(app, kind, section, id).await?;
            Ok(match (target, record) {
                (_, None) => None,
                (FrontDeskRecordTarget::Sale, Some(CashierRecord::Sale(ticket))) => {
                    Some(FrontDeskRecord::Sale(ticket))
                }
                (FrontDeskRecordTarget::Shift, Some(CashierRecord::Shift(shift))) => {
                    Some(FrontDeskRecord::Shift(shift))
                }
                (FrontDeskRecordTarget::Receipt, Some(CashierRecord::Receipt(snapshot))) => {
                    Some(FrontDeskRecord::Receipt(snapshot))
                }
                (
                    FrontDeskRecordTarget::DayReport,
                    Some(CashierRecord::DayReport(close, report)),
                ) => Some(FrontDeskRecord::DayReport(close, report)),
                (
                    FrontDeskRecordTarget::InitialStock,
                    Some(CashierRecord::InitialStock(page)),
                ) => Some(FrontDeskRecord::InitialStock(page)),
                _ => None,
            })
        })
    }

    fn get_rooms_record<'a>(
        &'a self,
        app: &'a str,
        branch: &'a str,
        department: &'a str,
        kind: &'a str,
        section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<RoomsRecord>> {
        Box::pin(async move {
            let target = rooms_record_target(app, branch, department, kind, section)?;
            match target {}
        })
    }

    fn get_branch_rooms_record<'a>(
        &'a self,
        app: &'a str,
        branch: &'a str,
        kind: &'a str,
        section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<BranchRoomsRecord>> {
        Box::pin(async move {
            let target = branch_rooms_record_target(app, branch, kind, section)?;
            match target {}
        })
    }

    fn get_night_audit_record<'a>(
        &'a self,
        app: &'a str,
        branch: &'a str,
        department: &'a str,
        kind: &'a str,
        section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<NightAuditRecord>> {
        Box::pin(async move {
            let target = night_audit_record_target(app, branch, department, kind, section)?;
            match target {}
        })
    }

    fn get_today_record<'a>(
        &'a self,
        app: &'a str,
        branch: &'a str,
        kind: &'a str,
        section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<TodayRecord>> {
        Box::pin(async move {
            let target = today_record_target(app, branch, kind, section)?;
            match target {}
        })
    }

    fn get_holdings_record<'a>(
        &'a self,
        app: &'a str,
        holding: &'a str,
        kind: &'a str,
        section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<HoldingsRecord>> {
        Box::pin(async move {
            let target = holdings_record_target(app, holding, kind, section)?;
            match target {}
        })
    }

    fn get_holding_reservations_record<'a>(
        &'a self,
        app: &'a str,
        holding: &'a str,
        kind: &'a str,
        section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<HoldingReservationsRecord>> {
        Box::pin(async move {
            let target = holding_reservations_record_target(app, holding, kind, section)?;
            match target {}
        })
    }

    fn get_holding_night_audit_record<'a>(
        &'a self,
        app: &'a str,
        holding: &'a str,
        kind: &'a str,
        section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<HoldingNightAuditRecord>> {
        Box::pin(async move {
            let target = holding_night_audit_record_target(app, holding, kind, section)?;
            match target {}
        })
    }

    fn get_holding_today_record<'a>(
        &'a self,
        app: &'a str,
        holding: &'a str,
        kind: &'a str,
        section: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<HoldingTodayRecord>> {
        Box::pin(async move {
            let target = holding_today_record_target(app, holding, kind, section)?;
            match target {}
        })
    }
    fn list_pending_transfers<'a>(&'a self) -> Fut<'a, PendingPage> {
        Box::pin(async move {
            let reply = self.get_front("")?;
            let (data, context) = envelope_of(&reply.body)?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some()
                && data.get("companyId").and_then(Value::as_str).is_none()
            {
                return Err(PosError::Unavailable(
                    "workspace company mismatch".to_owned(),
                ));
            }
            scope_ok(&data, company.as_deref())?;
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            branch_slug_scope_ok(&context, branch.as_deref())?;
            let department = self
                .context
                .as_ref()
                .and_then(|context| context.department())
                .map(|department| department.to_owned());
            department_slug_scope_ok(&context, department.as_deref())?;
            identity_scope_ok(
                &data,
                &context,
                self.context.as_ref(),
                self.context_user.as_deref(),
            )?;
            pending_page_of(&data)
        })
    }

    fn verify_transfer<'a>(
        &'a self,
        payment: &'a str,
        version: i64,
        bank: &'a str,
        bank_version: i64,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            if payment.is_empty() || bank.is_empty() || version < 1 || bank_version < 1 {
                return Err(PosError::Invalid("Review the transfer and bank evidence.".into()));
            }
            let body = serde_json::json!({"id": payment, "expectedVersion": version, "bankTransactionId": bank, "bankVersion": bank_version});
            let key = command_key("pos.payment.verify_transfer", &[payment, &version.to_string(), bank, &bank_version.to_string()]);
            let reply = self
                .post_cmd("payment.verify_transfer", &body, &key)
                .map_err(|error| transfer_unknown("transfer verification", error))?;
            let data = data_of(&reply.body)
                .map_err(|error| transfer_unknown("transfer verification", error))?;
            if data.get("id").and_then(Value::as_str) == Some(payment)
                && data.get("state").and_then(Value::as_str) == Some("succeeded")
                && data.get("bankTransactionId").and_then(Value::as_str) == Some(bank)
            {
                Ok(())
            } else {
                Err(transfer_unknown(
                    "transfer verification",
                    PosError::Unavailable("transfer verification receipt mismatch".to_owned()),
                ))
            }
        })
    }

    fn cancel_transfer<'a>(&'a self, payment: &'a str, version: i64) -> Fut<'a, ()> {
        Box::pin(async move {
            if payment.is_empty() || version < 1 {
                return Err(PosError::Invalid("Review the transfer.".into()));
            }
            let body = serde_json::json!({"id": payment, "expectedVersion": version});
            let key = command_key("pos.payment.cancel_transfer", &[payment, &version.to_string()]);
            let reply = self
                .post_cmd("payment.cancel_transfer", &body, &key)
                .map_err(|error| transfer_unknown("transfer cancellation", error))?;
            let data = data_of(&reply.body)
                .map_err(|error| transfer_unknown("transfer cancellation", error))?;
            if data.get("id").and_then(Value::as_str) == Some(payment) {
                Ok(())
            } else {
                Err(transfer_unknown(
                    "transfer cancellation",
                    PosError::Unavailable("transfer cancellation receipt mismatch".to_owned()),
                ))
            }
        })
    }

    fn get_package<'a>(&'a self) -> Fut<'a, Option<PackageNotice>> {
        Box::pin(async move {
            let reply = self.get_front("")?;
            let (data, context) = envelope_of(&reply.body)?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if company.is_some()
                && data.get("companyId").and_then(Value::as_str).is_none()
            {
                return Err(PosError::Unavailable(
                    "workspace company mismatch".to_owned(),
                ));
            }
            scope_ok(&data, company.as_deref())?;
            let branch = self
                .context
                .as_ref()
                .and_then(|context| context.branch())
                .map(|branch| branch.to_owned());
            branch_slug_scope_ok(&context, branch.as_deref())?;
            let department = self
                .context
                .as_ref()
                .and_then(|context| context.department())
                .map(|department| department.to_owned());
            department_slug_scope_ok(&context, department.as_deref())?;
            identity_scope_ok(
                &data,
                &context,
                self.context.as_ref(),
                self.context_user.as_deref(),
            )?;
            Ok(package_of(&data))
        })
    }

    fn get_push_settings<'a>(&'a self) -> Fut<'a, PushSettings> {
        Box::pin(async move {
            if self.context.is_none() || self.context_user.is_none() {
                return Err(PosError::Invalid(
                    "Select an authorized POS workspace.".into(),
                ));
            }
            let scoped = self.send_headers().iter().any(|(name, value)| {
                name.eq_ignore_ascii_case("x-erpx-context-session") && pair_text(value)
            });
            if !scoped {
                return Err(PosError::Invalid(
                    "Select an authorized POS workspace.".into(),
                ));
            }
            let reply = self.get_push_reply()?;
            push_settings_of(&reply.body)
        })
    }

    fn get_provider_connection<'a>(&'a self) -> Fut<'a, ProviderConnectionPage> {
        Box::pin(async move {
            let reply = self.get_backoffice("?tab=settings")?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            provider_connection_page_of(&reply.body, company.as_deref())
        })
    }

    fn get_settlements<'a>(&'a self) -> Fut<'a, SettlementPage> {
        Box::pin(async move {
            let reply = self.get_backoffice("?tab=reports")?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            settlement_page_of(&reply.body, company.as_deref())
        })
    }

    fn connect_provider<'a>(&'a self, livemode: bool, refresh: bool) -> Fut<'a, String> {
        Box::pin(async move {
            let operation = if refresh {
                "connection.refresh"
            } else {
                "connection.create"
            };
            let body = serde_json::json!({"livemode": livemode});
            let live_text = livemode.to_string();
            let key = command_key(
                &format!("pos.{operation}"),
                &["provider-connect", &live_text],
            );
            let reply = self.post_cmd(operation, &body, &key)?;
            queued_receipt(&reply.body, operation)
        })
    }

    fn attach_exception_provider<'a>(
        &'a self,
        id: &'a str,
        provider_id: &'a str,
        accounting_date: &'a str,
        reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let id = clean_id(id, "Choose a current POS job.")?;
            let provider_id = clean_id(provider_id, "Review the provider reference.")?;
            let tail_ok = ["re_", "pyr_", "cs_"].iter().any(|prefix| {
                provider_id
                    .strip_prefix(prefix)
                    .is_some_and(|tail| {
                        !tail.is_empty()
                            && tail
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                    })
            });
            if !tail_ok {
                return Err(PosError::Invalid("Review the provider reference.".into()));
            }
            if !valid_business_date(accounting_date) {
                return Err(PosError::Invalid("Review the accounting date.".into()));
            }
            let reason = clean_reason(reason)?;
            let body = serde_json::json!({
                "id": id,
                "providerId": provider_id,
                "accountingDate": accounting_date,
                "reason": reason
            });
            let key = command_key(
                "pos.exception.attach_provider",
                &[id, provider_id, accounting_date, &reason],
            );
            let reply = self.post_cmd("exception.attach_provider", &body, &key)?;
            id_receipt(&reply.body, id, "exception attach")
        })
    }

    fn retry_exception<'a>(
        &'a self,
        id: &'a str,
        accounting_date: &'a str,
        reason: &'a str,
        refund_email: Option<&'a str>,
        refund_version: Option<i64>,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let id = clean_id(id, "Choose a current POS job.")?;
            if !valid_business_date(accounting_date) {
                return Err(PosError::Invalid("Review the accounting date.".into()));
            }
            let reason = clean_reason(reason)?;
            let email_text = refund_email.map(str::trim).filter(|value| !value.is_empty());
            if let Some(email) = email_text {
                if !provider_email_ok(email) {
                    return Err(PosError::Invalid(
                        "Review the refund instruction email.".into(),
                    ));
                }
                match refund_version {
                    Some(version) => clean_version(version)?,
                    None => {
                        return Err(PosError::Invalid(
                            "Review the refund instruction email.".into(),
                        ))
                    }
                }
            } else if refund_version.is_some() {
                return Err(PosError::Invalid(
                    "Review the refund instruction email.".into(),
                ));
            }
            let mut body = serde_json::json!({
                "id": id,
                "accountingDate": accounting_date,
                "reason": reason
            });
            if let Some(email) = email_text {
                body["refundInstructionsEmail"] = Value::String(email.to_owned());
                body["expectedRefundVersion"] = serde_json::json!(refund_version);
            }
            let version_text = refund_version.map(|value| value.to_string());
            let mut parts: Vec<&str> = vec![id, accounting_date, &reason];
            if let Some(email) = email_text {
                parts.push(email);
                parts.push(version_text.as_deref().unwrap_or_default());
            }
            let key = command_key("pos.exception.retry", &parts);
            let reply = self.post_cmd("exception.retry", &body, &key)?;
            id_receipt(&reply.body, id, "exception retry")
        })
    }

    fn refresh_settlements<'a>(
        &'a self,
        version: i64,
        accounting_date: &'a str,
        reason: &'a str,
    ) -> Fut<'a, String> {
        Box::pin(async move {
            clean_version(version)?;
            if !valid_business_date(accounting_date) {
                return Err(PosError::Invalid("Review the accounting date.".into()));
            }
            let reason = clean_reason(reason)?;
            let body = serde_json::json!({
                "expectedVersion": version,
                "accountingDate": accounting_date,
                "reason": reason
            });
            let version_text = version.to_string();
            let key = command_key(
                "pos.settlement.refresh",
                &[&version_text, accounting_date, &reason],
            );
            let reply = self.post_cmd("settlement.refresh", &body, &key)?;
            queued_receipt(&reply.body, "settlement.refresh")
        })
    }

    fn map_settlement<'a>(
        &'a self,
        id: &'a str,
        version: i64,
        journal_id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let id = clean_id(id, "Choose a current settlement.")?;
            clean_version(version)?;
            let journal_id = clean_id(journal_id, "Review the posted external journal.")?;
            let reason = clean_reason(reason)?;
            let body = serde_json::json!({
                "id": id,
                "expectedVersion": version,
                "journalId": journal_id,
                "reason": reason
            });
            let version_text = version.to_string();
            let key = command_key(
                "pos.settlement.map_external",
                &[id, &version_text, journal_id, &reason],
            );
            let reply = self.post_cmd("settlement.map_external", &body, &key)?;
            id_receipt(&reply.body, id, "settlement mapping")
        })
    }

    fn match_settlement<'a>(
        &'a self,
        id: &'a str,
        version: i64,
        bank_transaction_id: &'a str,
        bank_version: i64,
        reason: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let id = clean_id(id, "Choose a current settlement.")?;
            clean_version(version)?;
            let bank_transaction_id = clean_id(
                bank_transaction_id,
                "Choose a current bank transaction.",
            )?;
            clean_version(bank_version)?;
            let reason = clean_reason(reason)?;
            let body = serde_json::json!({
                "id": id,
                "expectedVersion": version,
                "bankTransactionId": bank_transaction_id,
                "bankVersion": bank_version,
                "reason": reason
            });
            let version_text = version.to_string();
            let bank_version_text = bank_version.to_string();
            let key = command_key(
                "pos.settlement.match",
                &[id, &version_text, bank_transaction_id, &bank_version_text, &reason],
            );
            let reply = self.post_cmd("settlement.match", &body, &key)?;
            id_receipt(&reply.body, id, "settlement match")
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
    fn line_note_and_modifiers_parse_typed_snapshot() {
        let full = json!({
            "id": "line-1", "quantity_milli": 2000, "returned_milli": 0,
            "price_minor": 5000, "discount_minor": 250, "subtotal_minor": 9500,
            "note": "Less oil",
            "modifiers_json": "[{\"id\":\"opt-1\",\"name\":\"Extra spicy\",\"priceMinor\":250,\"quantity\":2,\"groupId\":\"g1\",\"groupName\":\"Extras\"},{\"id\":\"opt-2\",\"name\":\"No sugar\",\"priceMinor\":0}]"
        });
        let line = line_of(&full).expect("complete line parses");
        assert_eq!(line.note, "Less oil");
        assert_eq!(
            line.modifiers,
            vec![
                LineModifier {
                    id: "opt-1".to_owned(),
                    name: "Extra spicy".to_owned(),
                    price_minor: 250,
                    quantity: 2,
                    group_id: Some("g1".to_owned()),
                    group_name: Some("Extras".to_owned()),
                },
                LineModifier {
                    id: "opt-2".to_owned(),
                    name: "No sugar".to_owned(),
                    price_minor: 0,
                    quantity: 1,
                    group_id: None,
                    group_name: None,
                },
            ]
        );
        let bare = json!({
            "id": "line-1", "quantity_milli": 2000, "returned_milli": 0,
            "price_minor": 5000, "discount_minor": 250, "subtotal_minor": 9500
        });
        let line = line_of(&bare).expect("line without note parses");
        assert_eq!(line.note, "");
        assert!(line.modifiers.is_empty());
        let array_form = json!({
            "id": "line-1", "quantity_milli": 2000, "returned_milli": 0,
            "price_minor": 5000, "discount_minor": 250, "subtotal_minor": 9500,
            "modifiers_json": [{"id": "opt-1", "name": "Extra", "priceMinor": 10}]
        });
        let line = line_of(&array_form).expect("array modifiers parse");
        assert_eq!(line.modifiers.len(), 1);
        assert_eq!(line.modifiers[0].quantity, 1);
    }

    #[test]
    fn line_note_and_modifiers_fail_closed_on_bad_response() {
        let base = json!({
            "id": "line-1", "quantity_milli": 2000, "returned_milli": 0,
            "price_minor": 5000, "discount_minor": 250, "subtotal_minor": 9500,
            "note": "ok", "modifiers_json": "[]"
        });
        let mut numeric_note = base.clone();
        numeric_note["note"] = json!(42);
        assert!(line_of(&numeric_note).is_none(), "numeric note must fail");
        let mut long_note = base.clone();
        long_note["note"] = json!("x".repeat(501));
        assert!(line_of(&long_note).is_none(), "long note must fail");
        for raw in [
            "not json",
            "{}",
            "[{\"name\":\"X\",\"priceMinor\":1}]",
            "[{\"id\":\"\",\"name\":\"X\",\"priceMinor\":1}]",
            "[{\"id\":\"o1\",\"priceMinor\":1}]",
            "[{\"id\":\"o1\",\"name\":\"X\"}]",
            "[{\"id\":\"o1\",\"name\":\"X\",\"priceMinor\":-1}]",
            "[{\"id\":\"o1\",\"name\":\"X\",\"priceMinor\":9007199254740992}]",
            "[{\"id\":\"o1\",\"name\":\"X\",\"priceMinor\":1,\"quantity\":0}]",
            "[{\"id\":\"o1\",\"name\":\"X\",\"priceMinor\":1,\"quantity\":100}]",
            "[{\"id\":\"o1\",\"name\":\"X\",\"priceMinor\":1,\"quantity\":\"2\"}]",
            "[{\"id\":\"o1\",\"name\":\"X\",\"priceMinor\":1,\"groupId\":7}]",
            "[{\"id\":\"o1\",\"name\":\"X\",\"priceMinor\":1},{\"id\":\"o1\",\"name\":\"Y\",\"priceMinor\":2}]",
            "[7]",
        ] {
            let mut bad = base.clone();
            bad["modifiers_json"] = json!(raw);
            assert!(line_of(&bad).is_none(), "bad modifiers must fail: {raw}");
        }
        let mut numeric_modifiers = base.clone();
        numeric_modifiers["modifiers_json"] = json!(7);
        assert!(
            line_of(&numeric_modifiers).is_none(),
            "numeric modifiers must fail"
        );
    }

    #[test]
    fn http_ticket_rejects_malformed_line_modifiers() {
        let bad = r#"{"data":{"sale":{"id":"s1","number":"S-1","state":"open","total_minor":500,"currency":"THB","business_date":"2026-12-16","version":2},"lines":[{"id":"l1","quantity_milli":1000,"returned_milli":0,"price_minor":500,"discount_minor":0,"subtotal_minor":500,"note":"ok","modifiers_json":"[{\"id\":\"o1\",\"name\":\"X\",\"priceMinor\":-5}]"}],"payments":[],"shifts":[]},"context":{}}"#;
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            SeatRec::new(bad, "{}"),
        );
        assert_eq!(
            run(port.get_ticket("s1")).expect_err("malformed line must fail"),
            PosError::Unavailable("malformed sale line".to_owned())
        );
        let good = r#"{"data":{"sale":{"id":"s1","number":"S-1","state":"open","total_minor":500,"currency":"THB","business_date":"2026-12-16","version":2},"lines":[{"id":"l1","quantity_milli":1000,"returned_milli":0,"price_minor":500,"discount_minor":0,"subtotal_minor":500,"note":"Less oil","modifiers_json":"[{\"id\":\"o1\",\"name\":\"Extra\",\"priceMinor\":100}]"}],"payments":[],"shifts":[]},"context":{}}"#;
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            SeatRec::new(good, "{}"),
        );
        let ticket = run(port.get_ticket("s1"))
            .expect("good ticket parses")
            .expect("ticket present");
        assert_eq!(ticket.lines[0].note, "Less oil");
        assert_eq!(ticket.lines[0].modifiers.len(), 1);
        assert_eq!(ticket.lines[0].modifiers[0].id, "o1");
    }

    fn opt(choice: &str, quantity: i64) -> ModifierSelection {
        ModifierSelection {
            group_id: None,
            choice_id: choice.to_owned(),
            quantity,
        }
    }

    #[test]
    fn http_add_line_with_modifiers_sends_selections_and_gates_bad_ones() {
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            SeatRec::new("", r#"{"data":{"id":"s1","version":3},"context":{}}"#),
        );
        run(port.add_line_with_modifiers(
            "s1",
            2,
            "p1",
            2000,
            0,
            "Less oil",
            &[opt("opt-1", 2)],
        ))
        .expect("add line with options");
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.contains(r#""note":"Less oil""#));
        assert!(posts[0].1.contains(r#""modifierSelections":"#));
        assert!(posts[0].1.contains(r#""choiceId":"opt-1""#));
        assert!(posts[0].1.contains(r#""quantity":2"#));
        for rows in [
            vec![opt("opt-1", 0)],
            vec![opt("opt-1", 100)],
            vec![opt("", 1)],
            vec![opt("opt-1", 1), opt("opt-1", 1)],
        ] {
            let port = HttpPosPort::new(
                "http://pos.test",
                "acme",
                Vec::new(),
                SeatRec::new("", "{}"),
            );
            assert_eq!(
                run(port.add_line_with_modifiers("s1", 2, "p1", 2000, 0, "", &rows))
                    .expect_err("bad selections must fail"),
                PosError::Invalid("Review the selected product options.".to_owned())
            );
            assert!(port.transport.posts().is_empty());
        }
        let long = "x".repeat(501);
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            SeatRec::new("", "{}"),
        );
        assert_eq!(
            run(port.add_line_with_modifiers(
                "s1",
                2,
                "p1",
                2000,
                0,
                &long,
                &[opt("opt-1", 1)],
            ))
            .expect_err("long note must fail"),
            PosError::Invalid("Review the line note.".to_owned())
        );
        assert!(port.transport.posts().is_empty());
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            SeatRec::new("", r#"{"data":{"id":"s1","version":9},"context":{}}"#),
        );
        assert_eq!(
            run(port.add_line_with_modifiers(
                "s1",
                2,
                "p1",
                2000,
                0,
                "",
                &[opt("opt-1", 1)],
            ))
            .expect_err("mismatched receipt must fail"),
            PosError::Unavailable("sale receipt mismatch".to_owned())
        );
    }

    #[test]
    fn http_update_line_note_and_modifiers_gate_catalogue_pair() {
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            SeatRec::new("", r#"{"data":{"id":"s1","version":3},"context":{}}"#),
        );
        run(port.update_line("s1", 2, "l1", 2000, 100, "Less oil", None, None, None))
            .expect("note-only update");
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.contains(r#""note":"Less oil""#));
        assert!(!posts[0].1.contains("modifierSelections"));
        let rows = [opt("opt-1", 1)];
        for (price, catalog) in [(None, None), (Some(5000), None), (None, Some(4)), (Some(5000), Some(0))] {
            let port = HttpPosPort::new(
                "http://pos.test",
                "acme",
                Vec::new(),
                SeatRec::new("", "{}"),
            );
            assert_eq!(
                run(port.update_line(
                    "s1",
                    2,
                    "l1",
                    2000,
                    0,
                    "",
                    Some(&rows),
                    price,
                    catalog,
                ))
                .expect_err("missing catalogue pair must fail"),
                PosError::Invalid(
                    "Review the current catalogue before changing options.".to_owned()
                )
            );
            assert!(port.transport.posts().is_empty());
        }
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            SeatRec::new("", "{}"),
        );
        assert_eq!(
            run(port.update_line(
                "s1",
                2,
                "l1",
                2000,
                0,
                "",
                Some(&rows),
                Some(-1),
                Some(4),
            ))
            .expect_err("negative expected price must fail"),
            PosError::Invalid("Enter a valid POS money amount.".to_owned())
        );
        assert!(port.transport.posts().is_empty());
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            SeatRec::new("", r#"{"data":{"id":"s1","version":3},"context":{}}"#),
        );
        run(port.update_line(
            "s1",
            2,
            "l1",
            2000,
            0,
            "Less oil",
            Some(&rows),
            Some(5000),
            Some(4),
        ))
        .expect("options update");
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.contains(r#""modifierSelections":"#));
        assert!(posts[0].1.contains(r#""expectedPriceMinor":5000"#));
        assert!(posts[0].1.contains(r#""expectedCatalogVersion":4"#));
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            SeatRec::new("", r#"{"data":{"id":"s2","version":3},"context":{}}"#),
        );
        assert_eq!(
            run(port.update_line(
                "s1",
                2,
                "l1",
                2000,
                0,
                "Less oil",
                Some(&rows),
                Some(5000),
                Some(4),
            ))
            .expect_err("mismatched receipt must fail"),
            PosError::Unavailable("sale receipt mismatch".to_owned())
        );
    }

    #[test]
    fn pay_money_requires_present_amount_and_refunded() {
        let full = json!({
            "state": "succeeded", "method": "cash",
            "amount_minor": 10000, "refunded_minor": 2500,
            "id": "pay-1", "version": 3, "payer_email": "payer@example.test",
            "checkout_url": "https://checkout.stripe.com/c/pay/cs_test_123", "qr_data": "qr-data-test-123",
            "provider_payment_confirmed": true
        });
        let pay = pay_of(&full).expect("complete payment parses");
        assert_eq!(pay.refunded_minor, 2500);
        assert_eq!(pay.id, "pay-1");
        assert_eq!(pay.version, 3);
        assert_eq!(pay.payer_email, "payer@example.test");
        assert_eq!(pay.checkout_url, "https://checkout.stripe.com/c/pay/cs_test_123");
        assert_eq!(pay.qr_data, "qr-data-test-123");
        assert!(pay.provider_confirmed);
        let no_refunded = json!({
            "state": "succeeded", "method": "cash", "amount_minor": 10000
        });
        assert!(pay_of(&no_refunded).is_none());
        let no_amount = json!({
            "state": "succeeded", "method": "cash", "refunded_minor": 0
        });
        assert!(pay_of(&no_amount).is_none());
        let bare = json!({
            "state": "pending", "method": "stripe_promptpay",
            "amount_minor": 10000, "refunded_minor": 0
        });
        let bare = pay_of(&bare).expect("payment without provider link parses");
        assert_eq!(bare.checkout_url, "");
        assert_eq!(bare.qr_data, "");
        assert!(!bare.provider_confirmed);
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
    fn shift_tender_totals_and_cash_expected_parse() {
        let shift = json!({
            "id": "sh-1", "state": "open", "opening_minor": 10000,
            "cash_expected_minor": 45000,
            "tender_totals": [
                {"method": "cash", "received_minor": 40000, "returned_minor": 5000},
                {"method": "transfer", "receivedMinor": 8000, "returnedMinor": 0},
                {"method": "", "received_minor": 1, "returned_minor": 0},
                {"method": "edc", "returned_minor": 0}
            ]
        });
        let parsed = shift_of(&shift).expect("complete shift parses");
        assert_eq!(parsed.cash_expected_minor, Some(45000));
        assert_eq!(parsed.tender_totals.len(), 2);
        assert_eq!(parsed.tender_totals[0].method, "cash");
        assert_eq!(parsed.tender_totals[0].received_minor, 40000);
        assert_eq!(parsed.tender_totals[0].returned_minor, 5000);
        assert_eq!(parsed.tender_totals[1].method, "transfer");
        assert_eq!(parsed.tender_totals[1].received_minor, 8000);
        let bare = json!({"id": "sh-2", "state": "open", "opening_minor": 1});
        let parsed = shift_of(&bare).expect("shift without tender totals parses");
        assert_eq!(parsed.cash_expected_minor, None);
        assert!(parsed.tender_totals.is_empty());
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

    #[test]
    fn payment_receipt_rejects_wrong_record_and_incomplete_success() {
        let ok = r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","version":4,"saleId":"sale-1"},"context":{"companyId":"company-1"}}"#;
        assert!(payment_receipt(ok, "sale-1", 3, Some("company-1")).is_ok());
        assert!(payment_receipt(ok, "sale-1", 3, None).is_ok());
        let mismatch = Err(PosError::Unavailable("payment receipt mismatch".to_owned()));
        let wrong_sale = r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","version":4,"saleId":"sale-2"},"context":{"companyId":"company-1"}}"#;
        assert_eq!(
            payment_receipt(wrong_sale, "sale-1", 3, Some("company-1")),
            mismatch
        );
        let wrong_record = r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","version":4,"saleId":"sale-1","state":"succeeded","bankTransactionId":"bank-1"},"context":{"companyId":"company-1"}}"#;
        assert!(payment_receipt(wrong_record, "sale-1", 3, Some("company-1")).is_err());
        let plain_id = r#"{"data":{"id":"pay-1","version":4,"saleId":"sale-1"},"context":{"companyId":"company-1"}}"#;
        assert!(payment_receipt(plain_id, "sale-1", 3, Some("company-1")).is_err());
        let no_version = r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","saleId":"sale-1"},"context":{"companyId":"company-1"}}"#;
        assert!(payment_receipt(no_version, "sale-1", 3, Some("company-1")).is_err());
        let stale_version = r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","version":3,"saleId":"sale-1"},"context":{"companyId":"company-1"}}"#;
        assert!(payment_receipt(stale_version, "sale-1", 3, Some("company-1")).is_err());
        let no_company = r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","version":4,"saleId":"sale-1"},"context":{}}"#;
        assert!(payment_receipt(no_company, "sale-1", 3, Some("company-1")).is_err());
        let wrong_company = r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","version":4,"saleId":"sale-1"},"context":{"companyId":"company-9"}}"#;
        assert!(payment_receipt(wrong_company, "sale-1", 3, Some("company-1")).is_err());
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

    struct BarePort;

    impl PosPort for BarePort {
        fn list_sales<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, SalePage> {
            Box::pin(async move {
                Err(PosError::Unavailable("bare port".to_owned()))
            })
        }

        fn get_sale<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Sale>> {
            Box::pin(async move {
                Err(PosError::Unavailable("bare port".to_owned()))
            })
        }

        fn list_shifts<'a>(&'a self) -> Fut<'a, ShiftPage> {
            Box::pin(async move {
                Err(PosError::Unavailable("bare port".to_owned()))
            })
        }

        fn get_shift<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Shift>> {
            Box::pin(async move {
                Err(PosError::Unavailable("bare port".to_owned()))
            })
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

    struct PairRec {
        calls: std::sync::Mutex<Vec<(String, String, Vec<(String, String)>, String)>>,
        get_status: u16,
        get_body: String,
        post_status: u16,
        post_body: String,
        fail_get: bool,
        fail_post: bool,
    }

    impl PairRec {
        fn new(get_status: u16, get_body: &str, post_status: u16, post_body: &str) -> Self {
            Self {
                calls: std::sync::Mutex::new(Vec::new()),
                get_status,
                get_body: get_body.to_owned(),
                post_status,
                post_body: post_body.to_owned(),
                fail_get: false,
                fail_post: false,
            }
        }

        fn posts(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.calls
                .lock()
                .expect("calls lock")
                .iter()
                .filter(|(method, _, _, _)| method == "POST")
                .cloned()
                .collect()
        }

        fn gets(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.calls
                .lock()
                .expect("calls lock")
                .iter()
                .filter(|(method, _, _, _)| method == "GET")
                .cloned()
                .collect()
        }
    }

    impl Transport for PairRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            if self.fail_get {
                return Err("pair get down".to_owned());
            }
            Ok(TransportResponse {
                status: self.get_status,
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
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            if self.fail_post {
                return Err("pair post down".to_owned());
            }
            Ok(TransportResponse {
                status: self.post_status,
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

    fn pair_hash() -> String {
        "a".repeat(64)
    }

    fn room_submit() -> RoomChargeSubmit {
        RoomChargeSubmit {
            command_id: "cmd-1".to_owned(),
            pair_id: "pair-1".to_owned(),
            amount_minor: 1500,
            property_id: "prop-1".to_owned(),
            stay_id: "stay-1".to_owned(),
            account_id: "acct-1".to_owned(),
        }
    }

    fn pair_port(rec: PairRec) -> HttpPosPort<PairRec> {
        let context =
            erpx_client::Context::new("company-1", "assign-1", 1, 1, Some("main".to_owned()), None)
                .expect("test context");
        HttpPosPort::new("http://pos.test", "acme", Vec::new(), rec)
            .with_context(context)
            .with_context_user("user-1")
    }

    fn head_count(headers: &[(String, String)], name: &str) -> usize {
        headers
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .count()
    }

    fn head<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn http_context_user_stamp_reaches_post_and_headers_once() {
        let context = erpx_client::Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context")
            .with_module("pos")
            .with_destination("pos")
            .with_proof("proof-1");
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            PairRec::new(200, "", 200, "{}"),
        )
        .with_context(context)
        .with_context_user("u-1");
        port.post_cmd("sale.create", &json!({}), "idem-key-1")
            .expect("post");
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert_eq!(head_count(&posts[0].2, "x-erpx-context-user"), 1);
        assert_eq!(head(&posts[0].2, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(head(&posts[0].2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(head(&posts[0].2, "x-erpx-context-module"), Some("pos"));
        assert_eq!(head(&posts[0].2, "x-erpx-context-proof"), Some("proof-1"));
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            PairRec::new(200, "", 200, "{}"),
        )
        .with_context(erpx_client::Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
        .with_context_user("u-1");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-1"));
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            vec![
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ("X-ERPX-REQUESTED-COMPANY".to_owned(), "stale-co".to_owned()),
                ("x-erpx-context-role".to_owned(), "stale-role".to_owned()),
                ("x-erpx-context-roles".to_owned(), "stale-roles".to_owned()),
            ],
            PairRec::new(200, "", 200, "{}"),
        )
        .with_context(erpx_client::Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
        .with_context_user("");
        let sent = port.send_headers();
        assert_eq!(head(&sent, "x-erpx-context-user"), None);
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 0);
        assert_eq!(head(&sent, "x-erpx-requested-company"), None);
        assert_eq!(head(&sent, "x-erpx-context-role"), None);
        assert_eq!(head(&sent, "x-erpx-context-roles"), None);
        assert_eq!(head(&sent, "x-erpx-context-company"), Some("co1"));
        let cleared = HttpPosPort::new(
            "http://pos.test",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            PairRec::new(200, "", 200, "{}"),
        )
        .with_context(erpx_client::Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
        .with_context_user("u-1")
        .with_context_user("");
        let sent = cleared.send_headers();
        assert_eq!(head(&sent, "x-erpx-context-user"), None);
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 0);
        assert_eq!(head(&sent, "x-erpx-context-company"), Some("co1"));
        let cleared = cleared.with_context_user("bad\nuser");
        let sent = cleared.send_headers();
        assert_eq!(head(&sent, "x-erpx-context-user"), None);
        let restamped = cleared.with_context_user("u-2");
        let sent = restamped.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-2"));
    }

    #[test]
    fn rejected_context_user_replacement_clears_prior_actor() {
        fn build(user: Option<&str>) -> HttpPosPort<PairRec> {
            let port = HttpPosPort::new(
                "http://pos.test",
                "acme",
                vec![
                    ("authorization".to_owned(), "Bearer current".to_owned()),
                    ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ],
                PairRec::new(200, "", 200, "{}"),
            )
            .with_context(
                erpx_client::Context::new("co1", "asg1", 7, 3, None, None).expect("context"),
            );
            match user {
                Some(user) => port.with_context_user(user),
                None => port,
            }
        }
        for rejected in ["".to_owned(), "a".repeat(257), "bad\nuser".to_owned()] {
            let port = build(Some("u-1")).with_context_user(rejected.clone());
            let sent = port.send_headers();
            assert_eq!(head_count(&sent, "x-erpx-context-user"), 0, "{rejected:?}");
            assert_eq!(head(&sent, "x-erpx-context-user"), None, "{rejected:?}");
            assert_eq!(head(&sent, "authorization"), Some("Bearer current"));
            assert_eq!(head(&sent, "x-erpx-context-company"), Some("co1"));
            assert_eq!(port.scope_stamp(), build(None).scope_stamp(), "{rejected:?}");
            let restamped = port.with_context_user("u-2");
            assert_eq!(head(&restamped.send_headers(), "x-erpx-context-user"), Some("u-2"));
        }
        let boundary = build(Some("u-1")).with_context_user("a".repeat(256));
        let sent = boundary.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user").map(str::len), Some(256));
        let unrelated = build(Some("u-1")).with_context(
            erpx_client::Context::new("co2", "asg1", 7, 3, None, None).expect("context"),
        );
        let sent = unrelated.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(head(&sent, "x-erpx-context-company"), Some("co2"));
    }

    #[test]
    fn http_scope_stamp_tracks_actor_company_branch_assignment() {
        let build = |company: &str, asg: &str, rev: u64, branch: Option<&str>, user: Option<&str>| {
            let ctx = erpx_client::Context::new(company, asg, rev, 3, branch.map(str::to_owned), None)
                .expect("context");
            let port = HttpPosPort::new("http://pos.test", "acme", Vec::new(), PairRec::new(200, "", 200, "{}"))
                .with_context(ctx);
            match user {
                Some(user) => port.with_context_user(user),
                None => port,
            }
        };
        let base = build("co1", "asg1", 7, None, Some("u-1"));
        assert_eq!(base.scope_stamp(), build("co1", "asg1", 7, None, Some("u-1")).scope_stamp());
        assert_ne!(base.scope_stamp(), build("co2", "asg1", 7, None, Some("u-1")).scope_stamp());
        assert_ne!(base.scope_stamp(), build("co1", "asg2", 7, None, Some("u-1")).scope_stamp());
        assert_ne!(base.scope_stamp(), build("co1", "asg1", 8, None, Some("u-1")).scope_stamp());
        assert_ne!(base.scope_stamp(), build("co1", "asg1", 7, Some("bkk"), Some("u-1")).scope_stamp());
        assert_ne!(base.scope_stamp(), build("co1", "asg1", 7, None, Some("u-2")).scope_stamp());
        assert_ne!(base.scope_stamp(), build("co1", "asg1", 7, None, None).scope_stamp());
        assert_eq!(
            build("co1", "asg1", 7, None, Some("u-1")).with_context_user("").scope_stamp(),
            build("co1", "asg1", 7, None, None).scope_stamp()
        );
        let plain = HttpPosPort::new("http://pos.test", "acme", Vec::new(), PairRec::new(200, "", 200, "{}"));
        let plain_stamp = plain.scope_stamp();
        assert_eq!(plain_stamp, "4:acme|0|");
        assert_eq!(
            plain.with_context_user("u-1").scope_stamp(),
            "9:acme\u{1f}|u-1|0|"
        );
        let plain_selected = |selector: &str| {
            HttpPosPort::new(
                "http://pos.test",
                "acme",
                vec![("x-erpx-requested-company".to_owned(), selector.to_owned())],
                PairRec::new(200, "", 200, "{}"),
            )
        };
        assert_eq!(plain_selected("co1").scope_stamp(), plain_selected("co1").scope_stamp());
        assert_eq!(plain_selected("co1").scope_stamp(), plain_stamp);
        assert_eq!(
            plain_selected("co1").scope_stamp(),
            plain_selected("co2").scope_stamp()
        );
        for colliding in ["", "acme|0|", "4:acme|0|", "0|"] {
            assert_eq!(plain_selected(colliding).scope_stamp(), "4:acme|0|", "{colliding}");
        }
        let colliding_slug = HttpPosPort::new(
            "http://pos.test",
            "acme|0|",
            Vec::new(),
            PairRec::new(200, "", 200, "{}"),
        );
        assert_eq!(colliding_slug.scope_stamp(), "7:acme|0||0|");
        assert_ne!(colliding_slug.scope_stamp(), plain_stamp);
        let guarded = HttpPosPort::new(
            "http://pos.test",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "co-other".to_owned())],
            PairRec::new(200, "", 200, "{}"),
        )
        .with_context(
            erpx_client::Context::new("co1", "asg1", 7, 3, None, None).expect("context"),
        )
        .with_context_user("u-1");
        assert_eq!(guarded.scope_stamp(), base.scope_stamp());
    }

    #[test]
    fn http_stale_context_record_never_reaches_wire() {
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-record".to_owned(), "stale-1".to_owned()),
                ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-2".to_owned()),
                ("x-erpx-context-record-extra".to_owned(), "keep-1".to_owned()),
                ("x-erpx-context-records".to_owned(), "keep-2".to_owned()),
            ],
            PairRec::new(200, "", 200, "{}"),
        )
        .with_context(erpx_client::Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
        .with_context_user("u-1");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-record"), 0);
        assert_eq!(head_count(&sent, "x-erpx-context-company"), 1);
        assert_eq!(head(&sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(head(&sent, "x-erpx-context-record-extra"), Some("keep-1"));
        assert_eq!(head(&sent, "x-erpx-context-records"), Some("keep-2"));
        port.get("").expect("get");
        let gets = port.transport.gets();
        assert_eq!(gets.len(), 1);
        assert_eq!(head_count(&gets[0].2, "x-erpx-context-record"), 0);
        assert_eq!(head_count(&gets[0].2, "x-erpx-context-company"), 1);
        assert_eq!(head(&gets[0].2, "x-erpx-context-record-extra"), Some("keep-1"));
        port.post_cmd("sale.create", &json!({}), "idem-key-1")
            .expect("post");
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert_eq!(head_count(&posts[0].2, "x-erpx-context-record"), 0);
        assert_eq!(head_count(&posts[0].2, "x-erpx-context-company"), 1);
        assert_eq!(head(&posts[0].2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(head(&posts[0].2, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(head(&posts[0].2, "x-erpx-context-records"), Some("keep-2"));
    }

    fn submit_ok_body() -> String {
        format!(
            r#"{{"command_id":"cmd-1","status":"confirmed","payload_hash":"{h}","held":null,"inboxSync":{{"outcome":"synced","code":"PAIR_INBOX_SYNCED","caseOpened":false,"commandId":"cmd-1"}},"receipt":{{"command_id":"cmd-1","pair_id":"pair-1","package_id":"pos","kind":"charge_to_room","payload_hash":"{h}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#,
            h = pair_hash()
        )
    }

    fn status_ok_body() -> String {
        format!(
            r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"confirmed","payloadHash":"{h}","checkedAt":120,"held":null,"inboxSync":{{"outcome":"synced","code":"PAIR_INBOX_SYNCED","caseOpened":false,"commandId":"cmd-1"}},"receipt":{{"outcome":"confirmed","reason":"posted","recordedAt":100,"checkedAt":120}}}}"#,
            h = pair_hash()
        )
    }

    #[test]
    fn pair_status_strings_roundtrip() {
        let known = [
            (PairCommandStatus::NotYetSent, "not_yet_sent"),
            (PairCommandStatus::AwaitingOutcome, "awaiting_outcome"),
            (PairCommandStatus::Denied, "denied"),
            (PairCommandStatus::Partial, "partial"),
            (PairCommandStatus::Confirmed, "confirmed"),
            (PairCommandStatus::Conflicted, "conflicted"),
        ];
        for (status, text) in known {
            assert_eq!(status.as_str(), text);
            assert_eq!(PairCommandStatus::parse(text), Some(status));
        }
        assert_eq!(PairCommandStatus::parse("done"), None);
        assert_eq!(PairCommandStatus::parse(""), None);
        assert_eq!(
            PairReceiptOutcome::parse("confirmed"),
            Some(PairReceiptOutcome::Confirmed)
        );
        assert_eq!(
            PairReceiptOutcome::parse("denied").map(|outcome| outcome.status()),
            Some(PairCommandStatus::Denied)
        );
        assert_eq!(
            PairReceiptOutcome::parse("partial").map(|outcome| outcome.status()),
            Some(PairCommandStatus::Partial)
        );
        assert_eq!(
            PairReceiptOutcome::parse("conflicted").map(|outcome| outcome.status()),
            Some(PairCommandStatus::Conflicted)
        );
        assert_eq!(PairReceiptOutcome::parse("awaiting_outcome"), None);
        let syncs = [
            (PairSyncOutcome::Synced, "synced"),
            (PairSyncOutcome::Skipped, "skipped"),
            (PairSyncOutcome::Failed, "failed"),
            (PairSyncOutcome::NotAttempted, "not_attempted"),
        ];
        for (outcome, text) in syncs {
            assert_eq!(outcome.as_str(), text);
            assert_eq!(PairSyncOutcome::parse(text), Some(outcome));
        }
        assert_eq!(PairSyncOutcome::parse("done"), None);
        assert_eq!(PairSyncOutcome::parse(""), None);
    }

    #[test]
    fn submit_confirms_with_one_post() {
        let port = pair_port(PairRec::new(200, "", 200, &submit_ok_body()));
        let reply = run(port.submit_room_charge(&room_submit())).expect("confirmed reply");
        assert_eq!(reply.command_id, "cmd-1");
        assert_eq!(reply.status, PairCommandStatus::Confirmed);
        assert_eq!(reply.held, None);
        assert!(reply.terminal());
        assert!(reply.fully_confirmed());
        assert_eq!(reply.inbox_sync.outcome, PairSyncOutcome::Synced);
        assert_eq!(reply.inbox_sync.command_id, "cmd-1");
        assert_eq!(reply.payload_hash, pair_hash());
        let receipt = reply.receipt.expect("receipt");
        assert_eq!(receipt.pair_id, "pair-1");
        assert_eq!(receipt.package_id, "pos");
        assert_eq!(receipt.kind, "charge_to_room");
        assert_eq!(receipt.outcome, PairReceiptOutcome::Confirmed);
        assert_eq!(receipt.reason, None);
        assert_eq!(receipt.recorded_at, 100);
        assert_eq!(receipt.checked_at, 100);
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(port.transport.gets().is_empty());
        assert_eq!(posts[0].1, "http://pos.test/pos/room-charges");
        assert!(
            posts[0]
                .2
                .iter()
                .any(|(name, value)| name == "idempotency-key" && value == "cmd-1")
        );
        assert!(
            posts[0]
                .2
                .iter()
                .any(|(name, value)| name == "content-type" && value == "application/json")
        );
        let sent: Value = serde_json::from_str(&posts[0].3).expect("posted json");
        let object = sent.as_object().expect("posted object");
        assert_eq!(object.len(), 6);
        assert_eq!(
            object.get("command_id").and_then(Value::as_str),
            Some("cmd-1")
        );
        assert_eq!(
            object.get("pair_id").and_then(Value::as_str),
            Some("pair-1")
        );
        assert_eq!(
            object.get("amount_minor").and_then(Value::as_i64),
            Some(1500)
        );
        assert_eq!(
            object.get("property_id").and_then(Value::as_str),
            Some("prop-1")
        );
        assert_eq!(
            object.get("stay_id").and_then(Value::as_str),
            Some("stay-1")
        );
        assert_eq!(
            object.get("account_id").and_then(Value::as_str),
            Some("acct-1")
        );
        assert!(!object.contains_key("company_id"));
        assert!(!object.contains_key("purpose"));
        assert!(!object.contains_key("payload_hash"));
    }

    #[test]
    fn submit_with_sale_operation_accepts_echo_bound_canonical_reply() {
        let canonical = format!("pos-room-charge-{}", "b".repeat(64));
        let h = pair_hash();
        let body = format!(
            r#"{{"command_id":"{canonical}","sale_operation_id":"sale-op-1","status":"confirmed","payload_hash":"{h}","held":null,"inboxSync":{{"outcome":"synced","code":"PAIR_INBOX_SYNCED","caseOpened":false,"commandId":"{canonical}"}},"receipt":{{"command_id":"{canonical}","pair_id":"pair-1","package_id":"pos","kind":"charge_to_room","payload_hash":"{h}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#
        );
        let port = pair_port(PairRec::new(200, "", 200, &body));
        let reply = run(port.submit_room_charge_with_operation(
            &room_submit(),
            Some("sale-op-1"),
        ))
        .expect("canonical reply");
        assert_eq!(reply.command_id, canonical);
        assert_eq!(reply.inbox_sync.command_id, canonical);
        assert_eq!(reply.receipt.expect("receipt").command_id, canonical);
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(
            posts[0]
                .2
                .iter()
                .any(|(name, value)| name == "idempotency-key" && value == "cmd-1")
        );
        let sent: Value = serde_json::from_str(&posts[0].3).expect("posted json");
        let object = sent.as_object().expect("posted object");
        assert_eq!(object.len(), 7);
        assert_eq!(
            object.get("sale_operation_id").and_then(Value::as_str),
            Some("sale-op-1")
        );
    }

    #[test]
    fn submit_with_sale_operation_rejects_unbound_replies() {
        let canonical = format!("pos-room-charge-{}", "b".repeat(64));
        let h = pair_hash();
        let cases = [
            format!(
                r#"{{"command_id":"{canonical}","status":"awaiting_outcome","payload_hash":"{h}","receipt":null}}"#
            ),
            format!(
                r#"{{"command_id":"{canonical}","sale_operation_id":"sale-op-2","status":"awaiting_outcome","payload_hash":"{h}","receipt":null}}"#
            ),
            format!(
                r#"{{"command_id":"cmd-1","sale_operation_id":"sale-op-1","status":"awaiting_outcome","payload_hash":"{h}","receipt":null}}"#
            ),
            format!(
                r#"{{"command_id":"{canonical}","sale_operation_id":"sale-op-1","status":"confirmed","payload_hash":"{h}","receipt":{{"command_id":"cmd-1","pair_id":"pair-1","package_id":"pos","kind":"charge_to_room","payload_hash":"{h}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#
            ),
            format!(
                r#"{{"command_id":"{canonical}","sale_operation_id":"sale-op-1","status":"confirmed","payload_hash":"{h}","inboxSync":{{"outcome":"synced","code":"PAIR_INBOX_SYNCED","caseOpened":false,"commandId":"cmd-1"}},"receipt":{{"command_id":"{canonical}","pair_id":"pair-1","package_id":"pos","kind":"charge_to_room","payload_hash":"{h}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#
            ),
            format!(
                r#"{{"command_id":"{canonical}","sale_operation_id":"sale-op-1","status":"confirmed","payload_hash":"{h}","receipt":{{"command_id":"{canonical}","sale_operation_id":"sale-op-2","pair_id":"pair-1","package_id":"pos","kind":"charge_to_room","payload_hash":"{h}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#
            ),
        ];
        for body in cases {
            let port = pair_port(PairRec::new(200, "", 200, &body));
            assert!(matches!(
                run(port.submit_room_charge_with_operation(
                    &room_submit(),
                    Some("sale-op-1")
                )),
                Err(PosError::Unavailable(_))
            ));
            assert_eq!(port.transport.posts().len(), 1);
            assert!(port.transport.gets().is_empty());
        }
    }

    #[test]
    fn submit_with_sale_operation_invalid_skips_transport() {
        for operation in ["", "sale op 1"] {
            let port = pair_port(PairRec::new(200, "", 200, &submit_ok_body()));
            assert!(matches!(
                run(port.submit_room_charge_with_operation(
                    &room_submit(),
                    Some(operation)
                )),
                Err(PosError::Invalid(_))
            ));
            assert!(port.transport.posts().is_empty());
            assert!(port.transport.gets().is_empty());
        }
    }

    #[test]
    fn submit_legacy_rejects_canonical_echoed_reply() {
        let canonical = format!("pos-room-charge-{}", "b".repeat(64));
        let body = format!(
            r#"{{"command_id":"{canonical}","sale_operation_id":"sale-op-1","status":"awaiting_outcome","payload_hash":"{}","receipt":null}}"#,
            pair_hash()
        );
        let port = pair_port(PairRec::new(200, "", 200, &body));
        assert!(matches!(
            run(port.submit_room_charge(&room_submit())),
            Err(PosError::Unavailable(_))
        ));
        assert_eq!(port.transport.posts().len(), 1);
    }

    #[test]
    fn submit_held_reply_parses_and_posts_once() {
        let body = format!(
            r#"{{"command_id":"cmd-1","status":"confirmed","payload_hash":"{h}","held":"PAIR_APP_GRANT_REVOKED","receipt":{{"command_id":"cmd-1","pair_id":"pair-1","package_id":"pos","kind":"charge_to_room","payload_hash":"{h}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#,
            h = pair_hash()
        );
        let port = pair_port(PairRec::new(200, "", 200, &body));
        let reply = run(port.submit_room_charge(&room_submit())).expect("held reply");
        assert_eq!(reply.status, PairCommandStatus::Confirmed);
        assert_eq!(reply.held.as_deref(), Some("PAIR_APP_GRANT_REVOKED"));
        assert!(!reply.fully_confirmed());
        assert!(reply.receipt.is_some());
        assert_eq!(port.transport.posts().len(), 1);
        assert!(port.transport.gets().is_empty());
    }

    #[test]
    fn submit_inbox_failed_parses_without_full_confirmation() {
        let body = format!(
            r#"{{"command_id":"cmd-1","status":"confirmed","payload_hash":"{h}","held":null,"inboxSync":{{"outcome":"failed","code":"PAIR_OUTCOME_CASE_CONFLICT","caseOpened":false,"commandId":"cmd-1"}},"receipt":{{"command_id":"cmd-1","pair_id":"pair-1","package_id":"pos","kind":"charge_to_room","payload_hash":"{h}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#,
            h = pair_hash()
        );
        let port = pair_port(PairRec::new(200, "", 200, &body));
        let reply = run(port.submit_room_charge(&room_submit())).expect("inbox failed reply");
        assert_eq!(reply.status, PairCommandStatus::Confirmed);
        assert_eq!(reply.held, None);
        assert_eq!(reply.inbox_sync.outcome, PairSyncOutcome::Failed);
        assert_eq!(reply.inbox_sync.code, "PAIR_OUTCOME_CASE_CONFLICT");
        assert_eq!(reply.inbox_sync.command_id, "cmd-1");
        assert!(reply.terminal());
        assert!(!reply.fully_confirmed());
        assert_eq!(port.transport.posts().len(), 1);
        assert!(port.transport.gets().is_empty());
    }

    #[test]
    fn submit_missing_inbox_sync_is_pending_not_success() {
        let body = format!(
            r#"{{"command_id":"cmd-1","status":"confirmed","payload_hash":"{h}","held":null,"receipt":{{"command_id":"cmd-1","pair_id":"pair-1","package_id":"pos","kind":"charge_to_room","payload_hash":"{h}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#,
            h = pair_hash()
        );
        let port = pair_port(PairRec::new(200, "", 200, &body));
        let reply = run(port.submit_room_charge(&room_submit())).expect("missing inbox reply");
        assert_eq!(reply.inbox_sync.outcome, PairSyncOutcome::NotAttempted);
        assert_eq!(reply.inbox_sync.command_id, "cmd-1");
        assert!(!reply.fully_confirmed());
        assert_eq!(port.transport.posts().len(), 1);
    }

    #[test]
    fn submit_null_held_parses_as_none() {
        let body = format!(
            r#"{{"command_id":"cmd-1","status":"awaiting_outcome","payload_hash":"{}","held":null,"receipt":null}}"#,
            pair_hash()
        );
        let port = pair_port(PairRec::new(200, "", 200, &body));
        let reply = run(port.submit_room_charge(&room_submit())).expect("null held reply");
        assert_eq!(reply.status, PairCommandStatus::AwaitingOutcome);
        assert_eq!(reply.held, None);
        assert_eq!(port.transport.posts().len(), 1);
        assert_eq!(port.transport.gets().len(), 1);
    }

    #[test]
    fn submit_awaiting_checks_status_once_without_repeat_post() {
        let body = format!(
            r#"{{"command_id":"cmd-1","status":"awaiting_outcome","payload_hash":"{}","receipt":null}}"#,
            pair_hash()
        );
        let port = pair_port(PairRec::new(200, &status_ok_body(), 200, &body));
        let reply = run(port.submit_room_charge(&room_submit())).expect("resolved reply");
        assert_eq!(reply.status, PairCommandStatus::Confirmed);
        assert!(reply.terminal());
        assert!(reply.fully_confirmed());
        let receipt = reply.receipt.expect("folded receipt");
        assert_eq!(receipt.command_id, "cmd-1");
        assert_eq!(receipt.pair_id, "pair-1");
        assert_eq!(receipt.package_id, "pos");
        assert_eq!(receipt.kind, "charge_to_room");
        assert_eq!(receipt.payload_hash, pair_hash());
        assert_eq!(receipt.outcome, PairReceiptOutcome::Confirmed);
        assert_eq!(receipt.reason.as_deref(), Some("posted"));
        assert_eq!(port.transport.posts().len(), 1);
        let gets = port.transport.gets();
        assert_eq!(gets.len(), 1);
        assert_eq!(
            gets[0].1,
            "http://pos.test/api/v1/pos/pair-commands/pair-1/cmd-1/status"
        );
    }

    #[test]
    fn submit_awaiting_missing_status_state_stays_awaiting() {
        let body = format!(
            r#"{{"command_id":"cmd-1","status":"awaiting_outcome","payload_hash":"{}","receipt":null}}"#,
            pair_hash()
        );
        let port = pair_port(PairRec::new(
            404,
            r#"{"error":{"code":"INSTALLATION_PAIR_NOT_FOUND","message":"missing"}}"#,
            200,
            &body,
        ));
        let reply = run(port.submit_room_charge(&room_submit())).expect("awaiting reply");
        assert_eq!(reply.status, PairCommandStatus::AwaitingOutcome);
        assert!(!reply.terminal());
        assert_eq!(reply.receipt, None);
        assert_eq!(port.transport.posts().len(), 1);
        assert_eq!(port.transport.gets().len(), 1);
    }

    #[test]
    fn submit_awaiting_mismatched_status_hash_stays_awaiting() {
        let body = format!(
            r#"{{"command_id":"cmd-1","status":"awaiting_outcome","payload_hash":"{}","receipt":null}}"#,
            pair_hash()
        );
        let status_body = status_ok_body().replace(&pair_hash(), &"b".repeat(64));
        let port = pair_port(PairRec::new(200, &status_body, 200, &body));
        let reply = run(port.submit_room_charge(&room_submit())).expect("awaiting reply");
        assert_eq!(reply.status, PairCommandStatus::AwaitingOutcome);
        assert!(!reply.terminal());
        assert_eq!(reply.receipt, None);
        assert_eq!(port.transport.posts().len(), 1);
        assert_eq!(port.transport.gets().len(), 1);
    }

    #[test]
    fn submit_lost_response_resolves_via_status_without_repeat_post() {
        let mut rec = PairRec::new(200, &status_ok_body(), 200, "");
        rec.fail_post = true;
        let port = pair_port(rec);
        let reply = run(port.submit_room_charge(&room_submit())).expect("resolved reply");
        assert_eq!(reply.status, PairCommandStatus::Confirmed);
        assert!(reply.terminal());
        assert_eq!(port.transport.posts().len(), 1);
        assert_eq!(port.transport.gets().len(), 1);
    }

    #[test]
    fn submit_lost_response_without_status_stays_unknown() {
        let mut rec = PairRec::new(200, "", 200, &submit_ok_body());
        rec.fail_post = true;
        let port = pair_port(rec);
        let failed = run(port.submit_room_charge(&room_submit()));
        assert!(matches!(failed, Err(PosError::Unavailable(_))));
        assert_eq!(port.transport.posts().len(), 1);
        assert_eq!(port.transport.gets().len(), 1);
    }

    #[test]
    fn submit_lost_response_with_operation_does_not_fold_legacy_status() {
        let mut rec = PairRec::new(200, &status_ok_body(), 200, "");
        rec.fail_post = true;
        let port = pair_port(rec);
        let failed = run(port.submit_room_charge_with_operation(
            &room_submit(),
            Some("sale-op-1"),
        ));
        assert!(matches!(failed, Err(PosError::Unavailable(_))));
        assert_eq!(port.transport.posts().len(), 1);
        assert!(port.transport.gets().is_empty());
    }

    #[test]
    fn transfer_lost_and_unverified_outcomes_stay_unknown_with_same_key() {
        let mut lost_rec = PairRec::new(200, "", 200, "");
        lost_rec.fail_post = true;
        let lost = pair_port(lost_rec);
        let failed = run(lost.verify_transfer("pay-1", 2, "bank-1", 1));
        assert!(matches!(&failed, Err(PosError::Unavailable(message)) if message.contains("outcome unknown") && message.contains("same idempotency key")));
        let posts = lost.transport.posts();
        assert_eq!(posts.len(), 1);
        assert_eq!(
            head(&posts[0].2, "idempotency-key"),
            Some(command_key("pos.payment.verify_transfer", &["pay-1", "2", "bank-1", "1"]).as_str())
        );
        let unverified = pair_port(PairRec::new(
            200,
            "",
            200,
            r#"{"data":{"id":"pay-1","state":"pending","bankTransactionId":"bank-1"}}"#,
        ));
        let failed = run(unverified.verify_transfer("pay-1", 2, "bank-1", 1));
        assert!(matches!(&failed, Err(PosError::Unavailable(message)) if message.contains("receipt mismatch") && message.contains("outcome unknown")));
        assert_eq!(unverified.transport.posts().len(), 1);
        let denied = pair_port(PairRec::new(
            200,
            "",
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        ));
        assert_eq!(
            run(denied.verify_transfer("pay-1", 2, "bank-1", 1)),
            Err(PosError::Forbidden)
        );
        let mut cancel_rec = PairRec::new(200, "", 200, "");
        cancel_rec.fail_post = true;
        let cancel = pair_port(cancel_rec);
        let failed = run(cancel.cancel_transfer("pay-1", 2));
        assert!(matches!(&failed, Err(PosError::Unavailable(message)) if message.contains("outcome unknown") && message.contains("same idempotency key")));
        assert_eq!(cancel.transport.posts().len(), 1);
    }

    #[test]
    fn submit_error_statuses_post_once() {
        let down = pair_port(PairRec::new(
            200,
            "",
            503,
            r#"{"error":{"code":"PAIR_DESTINATION_UNAVAILABLE","message":"down"}}"#,
        ));
        assert!(matches!(
            run(down.submit_room_charge(&room_submit())),
            Err(PosError::Unavailable(_))
        ));
        assert_eq!(down.transport.posts().len(), 1);
        assert!(down.transport.gets().is_empty());
        let conflict = pair_port(PairRec::new(
            200,
            "",
            409,
            r#"{"error":{"code":"PAIR_CHARGE_TARGET_MISMATCH","message":"target changed"}}"#,
        ));
        assert_eq!(
            run(conflict.submit_room_charge(&room_submit())),
            Err(PosError::Conflict("target changed".to_owned()))
        );
        assert_eq!(conflict.transport.posts().len(), 1);
        let invalid = pair_port(PairRec::new(
            200,
            "",
            422,
            r#"{"error":{"code":"PAIR_COMMAND_INVALID","message":"bad amount"}}"#,
        ));
        assert_eq!(
            run(invalid.submit_room_charge(&room_submit())),
            Err(PosError::Invalid("bad amount".to_owned()))
        );
        assert_eq!(invalid.transport.posts().len(), 1);
    }

    #[test]
    fn day_close_and_room_reads_carry_actor_stamp() {
        let closes = r#"{"rows":[{"id":"dc1","company_id":"company-1","branch_id":"main","business_date":"2026-12-17","currency":"THB","state":"prepared","prepared_by":"user-1","confirmed_by":null,"version":"1","snapshot_json":"{}"}]}"#;
        let port = pair_port(PairRec::new(200, "", 200, closes));
        let page = run(port.list_day_closes()).expect("day closes");
        assert_eq!(page.items.len(), 1);
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.ends_with("/api/v1/holdings/acme/pos/day-closes"));
        assert_eq!(head_count(&posts[0].2, "x-erpx-context-company"), 1);
        assert_eq!(head(&posts[0].2, "x-erpx-context-company"), Some("company-1"));
        assert_eq!(head_count(&posts[0].2, "x-erpx-context-user"), 1);
        assert_eq!(head(&posts[0].2, "x-erpx-context-user"), Some("user-1"));
        assert_eq!(head_count(&posts[0].2, "x-erpx-context-assignment"), 1);
        let room = r#"{"data":[{"id":"rr-1","company_id":"company-1","branch_id":"main","sale_id":"sale-1","property_id":"prop-1","sale_version":3,"property_version":1,"restock_line_ids_json":"[]","number":"POS_1","state":"requested","version":1,"reason":"Wrong charge","amount_minor":5000,"requested_by":"user-1","pos_approved_by":null,"created_by":"user-2","charged_by":null,"updated_at":1,"source_current":true,"stage":"pos","canAct":true,"canApprove":true,"reasonDisabled":null}]}"#;
        let port = pair_port(PairRec::new(200, room, 200, ""));
        let rows = run(port.list_room_charge_reviews(None)).expect("room rows");
        assert_eq!(rows.len(), 1);
        let gets = port.transport.gets();
        assert_eq!(gets.len(), 1);
        assert!(gets[0].1.contains("/pos/room-charge-reversals"));
        assert_eq!(head_count(&gets[0].2, "x-erpx-context-company"), 1);
        assert_eq!(head(&gets[0].2, "x-erpx-context-company"), Some("company-1"));
        assert_eq!(head_count(&gets[0].2, "x-erpx-context-user"), 1);
        assert_eq!(head(&gets[0].2, "x-erpx-context-user"), Some("user-1"));
    }

    #[test]
    fn signed_out_reads_and_submit_deny_without_records() {
        let expired = r#"{"error":{"code":"UNAUTHENTICATED","message":"expired"}}"#;
        let closes = pair_port(PairRec::new(401, expired, 401, expired));
        assert_eq!(run(closes.list_day_closes()), Err(PosError::Unauthorized));
        let posts = closes.transport.posts();
        assert_eq!(posts.len(), 1);
        assert_eq!(head(&posts[0].2, "x-erpx-context-company"), Some("company-1"));
        assert_eq!(head(&posts[0].2, "x-erpx-context-user"), Some("user-1"));
        let room = pair_port(PairRec::new(401, expired, 401, expired));
        assert_eq!(
            run(room.list_room_charge_reviews(None)),
            Err(PosError::Unauthorized)
        );
        assert_eq!(room.transport.gets().len(), 1);
        assert!(room.transport.posts().is_empty());
        let submit = pair_port(PairRec::new(401, expired, 401, expired));
        assert_eq!(
            run(submit.submit_room_charge(&room_submit())),
            Err(PosError::Unauthorized)
        );
        assert_eq!(submit.transport.posts().len(), 1);
        assert!(submit.transport.gets().is_empty());
        assert_eq!(
            head(&submit.transport.posts()[0].2, "idempotency-key"),
            Some("cmd-1")
        );
    }

    #[test]
    fn submit_invalid_requests_skip_transport() {
        let mut zero_amount = room_submit();
        zero_amount.amount_minor = 0;
        let mut negative_amount = room_submit();
        negative_amount.amount_minor = -1;
        let mut empty_command = room_submit();
        empty_command.command_id = String::new();
        let mut spaced_pair = room_submit();
        spaced_pair.pair_id = "pair 1".to_owned();
        let mut empty_property = room_submit();
        empty_property.property_id = String::new();
        let mut long_stay = room_submit();
        long_stay.stay_id = "s".repeat(201);
        let mut control_account = room_submit();
        control_account.account_id = "acct\u{1}1".to_owned();
        let cases = [
            zero_amount,
            negative_amount,
            empty_command,
            spaced_pair,
            empty_property,
            long_stay,
            control_account,
        ];
        for request in cases {
            let port = pair_port(PairRec::new(200, "", 200, &submit_ok_body()));
            assert!(matches!(
                run(port.submit_room_charge(&request)),
                Err(PosError::Invalid(_))
            ));
            assert!(port.transport.posts().is_empty());
            assert!(port.transport.gets().is_empty());
        }
    }

    #[test]
    fn submit_scope_gates_skip_transport() {
        let plain = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, "", 200, &submit_ok_body()),
        );
        assert!(matches!(
            run(plain.submit_room_charge(&room_submit())),
            Err(PosError::Invalid(_))
        ));
        assert!(plain.transport.posts().is_empty());
        let no_branch = erpx_client::Context::new("company-1", "assign-1", 1, 1, None, None)
            .expect("test context");
        let unbranched = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, "", 200, &submit_ok_body()),
        )
        .with_context(no_branch);
        assert!(matches!(
            run(unbranched.submit_room_charge(&room_submit())),
            Err(PosError::Invalid(_))
        ));
        assert!(unbranched.transport.posts().is_empty());
        let with_department = erpx_client::Context::new(
            "company-1",
            "assign-1",
            1,
            1,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("test context");
        let departmented = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, "", 200, &submit_ok_body()),
        )
        .with_context(with_department);
        assert!(matches!(
            run(departmented.submit_room_charge(&room_submit())),
            Err(PosError::Invalid(_))
        ));
        assert!(departmented.transport.posts().is_empty());
        assert!(departmented.transport.gets().is_empty());
    }

    #[test]
    fn submit_malformed_replies_are_unavailable() {
        let hash = pair_hash();
        let cases = [
            format!(
                r#"{{"command_id":"cmd-9","status":"awaiting_outcome","payload_hash":"{hash}","receipt":null}}"#
            ),
            format!(
                r#"{{"command_id":"cmd-1","status":"done","payload_hash":"{hash}","receipt":null}}"#
            ),
            r#"{"command_id":"cmd-1","status":"awaiting_outcome","payload_hash":"short","receipt":null}"#
                .to_owned(),
            format!(
                r#"{{"command_id":"cmd-1","status":"confirmed","payload_hash":"{hash}","receipt":null}}"#
            ),
            format!(
                r#"{{"command_id":"cmd-1","status":"confirmed","payload_hash":"{hash}","receipt":{{"command_id":"cmd-1","pair_id":"pair-9","package_id":"pos","kind":"charge_to_room","payload_hash":"{hash}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#
            ),
            format!(
                r#"{{"command_id":"cmd-1","status":"confirmed","payload_hash":"{hash}","receipt":{{"command_id":"cmd-1","pair_id":"pair-1","package_id":"pms","kind":"charge_to_room","payload_hash":"{hash}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#
            ),
            format!(
                r#"{{"command_id":"cmd-1","status":"confirmed","payload_hash":"{hash}","receipt":{{"command_id":"cmd-1","pair_id":"pair-1","package_id":"pos","kind":"room_charge_reversal","payload_hash":"{hash}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#
            ),
            format!(
                r#"{{"command_id":"cmd-1","status":"confirmed","payload_hash":"{hash}","receipt":{{"command_id":"cmd-1","pair_id":"pair-1","package_id":"pos","kind":"charge_to_room","payload_hash":"{hash}","outcome":"denied","reason":null,"recorded_at":100,"checked_at":100}}}}"#
            ),
            format!(
                r#"{{"command_id":"cmd-1","status":"awaiting_outcome","payload_hash":"{hash}","held":7,"receipt":null}}"#
            ),
            format!(
                r#"{{"command_id":"cmd-1","status":"awaiting_outcome","payload_hash":"{hash}","held":"","receipt":null}}"#
            ),
            format!(
                r#"{{"command_id":"cmd-1","status":"confirmed","payload_hash":"{hash}","held":null,"inboxSync":{{"outcome":"synced","code":"PAIR_INBOX_SYNCED","caseOpened":false,"commandId":"cmd-9"}},"receipt":{{"command_id":"cmd-1","pair_id":"pair-1","package_id":"pos","kind":"charge_to_room","payload_hash":"{hash}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#
            ),
            format!(
                r#"{{"command_id":"cmd-1","status":"confirmed","payload_hash":"{hash}","held":null,"inboxSync":{{"outcome":"done","code":"PAIR_INBOX_SYNCED","caseOpened":false,"commandId":"cmd-1"}},"receipt":{{"command_id":"cmd-1","pair_id":"pair-1","package_id":"pos","kind":"charge_to_room","payload_hash":"{hash}","outcome":"confirmed","reason":null,"recorded_at":100,"checked_at":100}}}}"#
            ),
            "{}".to_owned(),
        ];
        for body in cases {
            let port = pair_port(PairRec::new(200, "", 200, &body));
            assert!(matches!(
                run(port.submit_room_charge(&room_submit())),
                Err(PosError::Unavailable(_))
            ));
            assert_eq!(port.transport.posts().len(), 1);
            assert!(port.transport.gets().is_empty());
        }
    }

    #[test]
    fn status_confirmed_parses_and_gets_once() {
        let port = pair_port(PairRec::new(200, &status_ok_body(), 200, ""));
        let status = run(port.pair_status("pair-1", "cmd-1")).expect("confirmed status");
        assert_eq!(status.command_id, "cmd-1");
        assert_eq!(status.pair_id, "pair-1");
        assert_eq!(status.company_id, "company-1");
        assert_eq!(status.branch_id.as_deref(), Some("branch-9"));
        assert_eq!(status.holding_id, "holding-1");
        assert_eq!(status.user_id, "user-1");
        assert_eq!(status.status, PairCommandStatus::Confirmed);
        assert!(status.terminal());
        assert!(status.fully_confirmed());
        assert_eq!(status.held, None);
        assert_eq!(status.inbox_sync.outcome, PairSyncOutcome::Synced);
        assert_eq!(status.inbox_sync.command_id, "cmd-1");
        assert_eq!(status.payload_hash, pair_hash());
        assert_eq!(status.checked_at, 120);
        let receipt = status.receipt.expect("status receipt");
        assert_eq!(receipt.outcome, PairReceiptOutcome::Confirmed);
        assert_eq!(receipt.reason.as_deref(), Some("posted"));
        assert_eq!(receipt.recorded_at, 100);
        assert_eq!(receipt.checked_at, 120);
        let gets = port.transport.gets();
        assert_eq!(gets.len(), 1);
        assert!(port.transport.posts().is_empty());
        assert_eq!(
            gets[0].1,
            "http://pos.test/api/v1/pos/pair-commands/pair-1/cmd-1/status"
        );
    }

    #[test]
    fn status_held_confirmed_parses_without_full_confirmation() {
        let body = format!(
            r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"confirmed","payloadHash":"{h}","checkedAt":120,"held":"FIELD_SHARING_POLICY_EXPIRED","inboxSync":{{"outcome":"synced","code":"PAIR_INBOX_SYNCED","caseOpened":true,"commandId":"cmd-1"}},"receipt":{{"outcome":"confirmed","reason":null,"recordedAt":100,"checkedAt":120}}}}"#,
            h = pair_hash()
        );
        let port = pair_port(PairRec::new(200, &body, 200, ""));
        let status = run(port.pair_status("pair-1", "cmd-1")).expect("held status");
        assert_eq!(status.status, PairCommandStatus::Confirmed);
        assert_eq!(status.held.as_deref(), Some("FIELD_SHARING_POLICY_EXPIRED"));
        assert_eq!(status.inbox_sync.outcome, PairSyncOutcome::Synced);
        assert!(status.inbox_sync.case_opened);
        assert!(status.terminal());
        assert!(!status.fully_confirmed());
        assert_eq!(port.transport.gets().len(), 1);
        assert!(port.transport.posts().is_empty());
    }

    #[test]
    fn status_inbox_pending_parses_without_full_confirmation() {
        let body = format!(
            r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"confirmed","payloadHash":"{h}","checkedAt":120,"held":null,"inboxSync":{{"outcome":"skipped","code":"PAIR_INBOX_SYNC_SKIPPED_NO_CALLER_BINDING","caseOpened":false,"commandId":"cmd-1"}},"receipt":{{"outcome":"confirmed","reason":null,"recordedAt":100,"checkedAt":120}}}}"#,
            h = pair_hash()
        );
        let port = pair_port(PairRec::new(200, &body, 200, ""));
        let status = run(port.pair_status("pair-1", "cmd-1")).expect("pending inbox status");
        assert_eq!(status.held, None);
        assert_eq!(status.inbox_sync.outcome, PairSyncOutcome::Skipped);
        assert_eq!(status.inbox_sync.command_id, "cmd-1");
        assert!(status.terminal());
        assert!(!status.fully_confirmed());
        assert_eq!(port.transport.gets().len(), 1);
        assert!(port.transport.posts().is_empty());
    }

    #[test]
    fn status_awaiting_without_receipt_parses() {
        let body = format!(
            r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":null,"holdingId":"holding-1","userId":"user-1","status":"awaiting_outcome","payloadHash":"{}","checkedAt":90,"receipt":null}}"#,
            pair_hash()
        );
        let port = pair_port(PairRec::new(200, &body, 200, ""));
        let status = run(port.pair_status("pair-1", "cmd-1")).expect("awaiting status");
        assert_eq!(status.status, PairCommandStatus::AwaitingOutcome);
        assert!(!status.terminal());
        assert_eq!(status.branch_id, None);
        assert_eq!(status.receipt, None);
        assert_eq!(status.checked_at, 90);
        assert_eq!(port.transport.gets().len(), 1);
        assert!(port.transport.posts().is_empty());
    }

    #[test]
    fn status_mismatch_and_malformed_are_unavailable() {
        let hash = pair_hash();
        let cases = [
            format!(
                r#"{{"commandId":"cmd-9","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"awaiting_outcome","payloadHash":"{hash}","checkedAt":90,"receipt":null}}"#
            ),
            format!(
                r#"{{"commandId":"cmd-1","pairId":"pair-9","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"awaiting_outcome","payloadHash":"{hash}","checkedAt":90,"receipt":null}}"#
            ),
            format!(
                r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-9","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"awaiting_outcome","payloadHash":"{hash}","checkedAt":90,"receipt":null}}"#
            ),
            format!(
                r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"settled","payloadHash":"{hash}","checkedAt":90,"receipt":null}}"#
            ),
            r#"{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"awaiting_outcome","payloadHash":"short","checkedAt":90,"receipt":null}"#
                .to_owned(),
            format!(
                r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"confirmed","payloadHash":"{hash}","checkedAt":90,"receipt":null}}"#
            ),
            format!(
                r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"denied","payloadHash":"{hash}","checkedAt":90,"receipt":null}}"#
            ),
            format!(
                r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"awaiting_outcome","payloadHash":"{hash}","checkedAt":90,"receipt":{{"outcome":"confirmed","reason":null,"recordedAt":100,"checkedAt":100}}}}"#
            ),
            format!(
                r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"awaiting_outcome","payloadHash":"{hash}","checkedAt":90,"held":7,"receipt":null}}"#
            ),
            format!(
                r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"awaiting_outcome","payloadHash":"{hash}","checkedAt":90,"held":"","receipt":null}}"#
            ),
            format!(
                r#"{{"commandId":"cmd-1","pairId":"pair-1","companyId":"company-1","branchId":"branch-9","holdingId":"holding-1","userId":"user-1","status":"awaiting_outcome","payloadHash":"{hash}","checkedAt":90,"inboxSync":{{"outcome":"synced","code":"PAIR_INBOX_SYNCED","caseOpened":false,"commandId":"cmd-9"}},"receipt":null}}"#
            ),
            "{}".to_owned(),
        ];
        for body in cases {
            let port = pair_port(PairRec::new(200, &body, 200, ""));
            assert!(matches!(
                run(port.pair_status("pair-1", "cmd-1")),
                Err(PosError::Unavailable(_))
            ));
            assert_eq!(port.transport.gets().len(), 1);
            assert!(port.transport.posts().is_empty());
        }
    }

    #[test]
    fn status_wrong_signed_in_context_is_unavailable() {
        let wrong_company = pair_port(PairRec::new(
            200,
            &status_ok_body().replace("company-1", "company-9"),
            200,
            "",
        ));
        assert_eq!(
            run(wrong_company.pair_status("pair-1", "cmd-1")),
            Err(PosError::Unavailable(
                "pair status company mismatch".to_owned()
            ))
        );
        assert_eq!(wrong_company.transport.gets().len(), 1);
        assert!(wrong_company.transport.posts().is_empty());
        let signed =
            pair_port(PairRec::new(200, &status_ok_body(), 200, "")).with_context_user("user-1");
        let checked = run(signed.pair_status("pair-1", "cmd-1")).expect("own status");
        assert_eq!(checked.user_id, "user-1");
        assert_eq!(checked.company_id, "company-1");
        let wrong_user = pair_port(PairRec::new(
            200,
            &status_ok_body().replace("\"userId\":\"user-1\"", "\"userId\":\"user-9\""),
            200,
            "",
        ))
        .with_context_user("user-1");
        assert_eq!(
            run(wrong_user.pair_status("pair-1", "cmd-1")),
            Err(PosError::Unavailable(
                "pair status user mismatch".to_owned()
            ))
        );
        assert_eq!(wrong_user.transport.gets().len(), 1);
        assert!(wrong_user.transport.posts().is_empty());
    }

    #[test]
    fn status_without_trusted_context_is_unavailable() {
        let context =
            erpx_client::Context::new("company-1", "assign-1", 1, 1, Some("main".to_owned()), None)
                .expect("test context");
        let bare = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &status_ok_body(), 200, ""),
        );
        assert_eq!(
            run(bare.pair_status("pair-1", "cmd-1")),
            Err(PosError::Unavailable(
                "pair status context required".to_owned()
            ))
        );
        assert_eq!(bare.transport.gets().len(), 1);
        assert!(bare.transport.posts().is_empty());
        let company_only = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &status_ok_body(), 200, ""),
        )
        .with_context(context.clone());
        assert_eq!(
            run(company_only.pair_status("pair-1", "cmd-1")),
            Err(PosError::Unavailable(
                "pair status context required".to_owned()
            ))
        );
        assert_eq!(company_only.transport.gets().len(), 1);
        assert!(company_only.transport.posts().is_empty());
        let user_only = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &status_ok_body(), 200, ""),
        )
        .with_context_user("user-1");
        assert_eq!(
            run(user_only.pair_status("pair-1", "cmd-1")),
            Err(PosError::Unavailable(
                "pair status context required".to_owned()
            ))
        );
        assert_eq!(user_only.transport.gets().len(), 1);
        assert!(user_only.transport.posts().is_empty());
        let trusted = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &status_ok_body(), 200, ""),
        )
        .with_context(context)
        .with_context_user("user-1");
        let checked = run(trusted.pair_status("pair-1", "cmd-1")).expect("trusted status");
        assert_eq!(checked.company_id, "company-1");
        assert_eq!(checked.user_id, "user-1");
    }

    #[test]
    fn status_invalid_ids_skip_transport() {
        let cases = [
            ("", "cmd-1"),
            ("pair 1", "cmd-1"),
            ("pair-1", ""),
            ("pair-1", "cmd 1"),
        ];
        for (pair_id, command_id) in cases {
            let port = pair_port(PairRec::new(200, &status_ok_body(), 200, ""));
            assert!(matches!(
                run(port.pair_status(pair_id, command_id)),
                Err(PosError::Invalid(_))
            ));
            assert!(port.transport.gets().is_empty());
            assert!(port.transport.posts().is_empty());
        }
    }

    #[test]
    fn status_http_errors_map() {
        let missing = pair_port(PairRec::new(
            404,
            r#"{"error":{"code":"INSTALLATION_PAIR_NOT_FOUND","message":"missing"}}"#,
            200,
            "",
        ));
        assert_eq!(
            run(missing.pair_status("pair-1", "cmd-1")),
            Err(PosError::NotFound)
        );
        assert_eq!(missing.transport.gets().len(), 1);
        let denied = pair_port(PairRec::new(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"expired"}}"#,
            200,
            "",
        ));
        assert_eq!(
            run(denied.pair_status("pair-1", "cmd-1")),
            Err(PosError::Unauthorized)
        );
        assert_eq!(denied.transport.gets().len(), 1);
        assert!(denied.transport.posts().is_empty());
    }

    #[test]
    fn bare_port_pair_defaults_fail_closed() {
        let port = BarePort;
        let request = room_submit();
        assert!(matches!(
            run(port.submit_room_charge(&request)),
            Err(PosError::Unavailable(_))
        ));
        assert!(matches!(
            run(port.pair_status("pair-1", "cmd-1")),
            Err(PosError::Unavailable(_))
        ));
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
    fn http_workspace_detail_company_scope() {
        let wrong = r#"{"data":{"companyId":"company-9","userId":"user-1","sale":{"id":"sale-1","number":"S-1","state":"open","total_minor":500,"currency":"THB","business_date":"2026-12-16"},"lines":[],"payments":[],"shifts":[]},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, wrong, 200, ""));
        assert_eq!(
            run(port.get_sale("sale-1")),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let port = pair_port(PairRec::new(200, wrong, 200, ""));
        assert_eq!(
            run(port.get_ticket("sale-1")),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        assert_eq!(port.transport.gets().len(), 1);
        let unscoped = r#"{"data":{"userId":"user-1","sale":{"id":"sale-1","number":"S-1","state":"open","total_minor":500,"currency":"THB","business_date":"2026-12-16"},"lines":[],"payments":[],"shifts":[]},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, unscoped, 200, ""));
        assert_eq!(
            run(port.get_sale("sale-1")),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let port = pair_port(PairRec::new(200, unscoped, 200, ""));
        assert_eq!(
            run(port.get_ticket("sale-1")),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let no_context = r#"{"data":{"companyId":"company-1","userId":"user-1","sale":{"id":"sale-1","number":"S-1","state":"open","total_minor":500,"currency":"THB","business_date":"2026-12-16"},"lines":[],"payments":[],"shifts":[]},"context":{"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, no_context, 200, ""));
        assert_eq!(
            run(port.get_sale("sale-1")),
            Err(PosError::Unavailable("workspace context mismatch".to_owned()))
        );
        let port = pair_port(PairRec::new(200, no_context, 200, ""));
        assert_eq!(
            run(port.get_ticket("sale-1")),
            Err(PosError::Unavailable("workspace context mismatch".to_owned()))
        );
        let shift_wrong = r#"{"data":{"companyId":"company-9","userId":"user-1","shifts":[{"id":"sh-1","register_name":"Counter","business_date":"2026-12-16","state":"open","opening_minor":10000}]},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, shift_wrong, 200, ""));
        assert_eq!(
            run(port.get_shift("sh-1")),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let shift_unscoped = r#"{"data":{"userId":"user-1","shifts":[{"id":"sh-1","register_name":"Counter","business_date":"2026-12-16","state":"open","opening_minor":10000}]},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, shift_unscoped, 200, ""));
        assert_eq!(
            run(port.get_shift("sh-1")),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let right = wrong.replace("company-9", "company-1");
        let port = pair_port(PairRec::new(200, &right, 200, ""));
        let sale = run(port.get_sale("sale-1"))
            .expect("matching scope sale")
            .expect("some sale");
        assert_eq!(sale.id, "sale-1");
        let port = pair_port(PairRec::new(403, wrong, 200, ""));
        assert_eq!(run(port.get_sale("sale-1")), Err(PosError::Forbidden));
    }

    #[test]
    fn http_history_list_company_scope() {
        let wrong = r#"{"data":{"companyId":"company-9","userId":"user-1","salesPage":{"items":[{"id":"s1","number":"S-1","state":"completed","total_minor":500,"currency":"THB","business_date":"2026-12-16"}],"nextCursor":"cur2"}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, wrong, 200, ""));
        assert_eq!(
            run(port.list_sales(Some("cur/1"))),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        assert_eq!(port.transport.gets().len(), 1);
        assert!(port.transport.gets()[0]
            .1
            .contains("tab=history&cursor=cur%2F1"));
        let port = pair_port(PairRec::new(200, wrong, 200, ""));
        assert_eq!(
            run(port.search_sales("S-1")),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        assert!(port.transport.gets()[0].1.contains("tab=history&q=S-1"));
        let right = wrong.replace("company-9", "company-1");
        let port = pair_port(PairRec::new(200, &right, 200, ""));
        let page = run(port.list_sales(Some("cur/1"))).expect("matching scope history");
        assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "s1");
        let port = pair_port(PairRec::new(200, &right, 200, ""));
        let found = run(port.search_sales("S-1")).expect("matching scope search");
        assert_eq!(found.items.len(), 1);
        assert_eq!(found.items[0].number, "S-1");
        let unscoped = r#"{"data":{"userId":"user-1","salesPage":{"items":[{"id":"s1","number":"S-1","state":"completed","total_minor":500,"currency":"THB","business_date":"2026-12-16"}],"nextCursor":"cur2"}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, unscoped, 200, ""));
        assert_eq!(
            run(port.list_sales(None)),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let port = pair_port(PairRec::new(200, unscoped, 200, ""));
        assert_eq!(
            run(port.search_sales("S-1")),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let row_wrong = right.replace(
            r#""id":"s1""#,
            r#""id":"s1","company_id":"company-9""#,
        );
        let port = pair_port(PairRec::new(200, &row_wrong, 200, ""));
        assert_eq!(
            run(port.list_sales(None)),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let bad_more = right.replace(r#""nextCursor":"cur2""#, r#""nextCursor":"cur2","hasMore":false"#);
        let port = pair_port(PairRec::new(200, &bad_more, 200, ""));
        assert_eq!(
            run(port.list_sales(None)),
            Err(PosError::Unavailable("malformed sales page".to_owned()))
        );
        let bad_cursor = right.replace(r#""nextCursor":"cur2""#, r#""nextCursor":7"#);
        let port = pair_port(PairRec::new(200, &bad_cursor, 200, ""));
        assert_eq!(
            run(port.list_sales(None)),
            Err(PosError::Unavailable("malformed sales page".to_owned()))
        );
        let dup = r#"{"data":{"companyId":"company-1","userId":"user-1","salesPage":{"items":[{"id":"s1","number":"S-1","state":"completed","total_minor":500,"currency":"THB","business_date":"2026-12-16"},{"id":"s1","number":"S-2","state":"completed","total_minor":700,"currency":"THB","business_date":"2026-12-16"}],"nextCursor":null}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, dup, 200, ""));
        assert_eq!(
            run(port.list_sales(None)),
            Err(PosError::Unavailable("malformed sale row".to_owned()))
        );
        let empty_id = right.replace(r#""id":"s1""#, r#""id":"""#);
        let port = pair_port(PairRec::new(200, &empty_id, 200, ""));
        assert_eq!(
            run(port.list_sales(None)),
            Err(PosError::Unavailable("malformed sale row".to_owned()))
        );
        let port = pair_port(PairRec::new(403, wrong, 200, ""));
        assert_eq!(run(port.list_sales(None)), Err(PosError::Forbidden));
    }

    #[test]
    fn http_cashier_list_branch_scope() {
        let sales_wrong = r#"{"data":{"companyId":"company-1","userId":"user-1","branchId":"11111111-2222-3333-4444-555555555555","salesPage":{"items":[{"id":"s1","number":"S-1","state":"completed","total_minor":500,"currency":"THB","business_date":"2026-12-16"}],"nextCursor":"cur2"}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"other"}}"#;
        let port = pair_port(PairRec::new(200, sales_wrong, 200, ""));
        assert_eq!(
            run(port.list_sales(None)),
            Err(PosError::Unavailable("workspace branch mismatch".to_owned()))
        );
        assert!(port.transport.gets()[0].1.contains("tab=history"));
        let sales_right = sales_wrong.replace(r#""branchSlug":"other""#, r#""branchSlug":"main""#);
        let port = pair_port(PairRec::new(200, &sales_right, 200, ""));
        let page = run(port.list_sales(None)).expect("matching branch history");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "s1");
        let branch_mismatch = PosError::Unavailable("workspace branch mismatch".to_owned());
        let shifts_wrong = r#"{"data":{"companyId":"company-1","userId":"user-1","branchId":"11111111-2222-3333-4444-555555555555","shifts":[{"id":"sh-1","register_name":"Counter","business_date":"2026-12-16","state":"open","opening_minor":10000}],"permissions":{"pos.sell":true,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"other","branchId":"11111111-2222-3333-4444-555555555555"}}"#;
        let port = pair_port(PairRec::new(200, shifts_wrong, 200, ""));
        assert_eq!(run(port.list_shifts()), Err(branch_mismatch.clone()));
        assert!(port.transport.gets()[0].1.contains("tab=shifts"));
        let shifts_right = shifts_wrong.replace(r#""branchSlug":"other""#, r#""branchSlug":"main""#);
        let port = pair_port(PairRec::new(200, &shifts_right, 200, ""));
        let shifts = run(port.list_shifts()).expect("matching branch shifts");
        assert_eq!(shifts.items.len(), 1);
        assert_eq!(shifts.items[0].id, "sh-1");
        let top_branch_wrong = shifts_right.replace(
            r#""userId":"user-1","branchId":"11111111-2222-3333-4444-555555555555""#,
            r#""userId":"user-1","branchId":"22222222-3333-4444-5555-666666666666""#,
        );
        let port = pair_port(PairRec::new(200, &top_branch_wrong, 200, ""));
        assert_eq!(run(port.list_shifts()), Err(branch_mismatch.clone()));
        let port = pair_port(PairRec::new(200, &top_branch_wrong, 200, ""));
        assert_eq!(run(port.get_shift("sh-1")), Err(branch_mismatch.clone()));
        let no_context_branch = shifts_right.replace(
            r#""branchSlug":"main","branchId":"11111111-2222-3333-4444-555555555555""#,
            r#""branchSlug":"main""#,
        );
        let port = pair_port(PairRec::new(200, &no_context_branch, 200, ""));
        assert_eq!(run(port.list_shifts()), Err(branch_mismatch.clone()));
        let row_branch_wrong = r#"{"data":{"companyId":"company-1","userId":"user-1","branchId":"11111111-2222-3333-4444-555555555555","shifts":[{"id":"sh-1","company_id":"company-1","branch_id":"22222222-3333-4444-5555-666666666666","register_name":"Counter","business_date":"2026-12-16","state":"closed","opening_minor":10000}]},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main","branchId":"11111111-2222-3333-4444-555555555555"}}"#;
        let port = pair_port(PairRec::new(200, row_branch_wrong, 200, ""));
        assert_eq!(run(port.list_shifts()), Err(branch_mismatch.clone()));
        let port = pair_port(PairRec::new(200, row_branch_wrong, 200, ""));
        assert_eq!(run(port.get_shift("sh-1")), Err(branch_mismatch.clone()));
        let row_branch_camel_wrong = row_branch_wrong.replace(
            r#""branch_id":"22222222-3333-4444-5555-666666666666""#,
            r#""branchId":"22222222-3333-4444-5555-666666666666""#,
        );
        let port = pair_port(PairRec::new(200, &row_branch_camel_wrong, 200, ""));
        assert_eq!(run(port.list_shifts()), Err(branch_mismatch));
        let row_right = row_branch_wrong.replace(
            r#""branch_id":"22222222-3333-4444-5555-666666666666""#,
            r#""branch_id":"11111111-2222-3333-4444-555555555555""#,
        );
        let row_company_wrong =
            row_right.replace(r#""company_id":"company-1""#, r#""company_id":"company-9""#);
        let port = pair_port(PairRec::new(200, &row_company_wrong, 200, ""));
        assert_eq!(
            run(port.list_shifts()),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let port = pair_port(PairRec::new(200, &row_right, 200, ""));
        let got = run(port.get_shift("sh-1"))
            .expect("matching row scope shift")
            .expect("some shift");
        assert_eq!(got.id, "sh-1");
        let register_branch_wrong = shifts_right.replace(
            r#""permissions":"#,
            r#""registers":[{"id":"reg-1","company_id":"company-1","branch_id":"22222222-3333-4444-5555-666666666666","warehouse_id":"wh-1","name":"Counter","mode":"retail","active":true,"version":1,"warehouse_name":"Main"}],"permissions":"#,
        );
        let port = pair_port(PairRec::new(200, &register_branch_wrong, 200, ""));
        assert_eq!(
            run(port.list_shifts()),
            Err(PosError::Unavailable("workspace branch mismatch".to_owned()))
        );
        let register_right = shifts_right.replace(
            r#""permissions":"#,
            r#""registers":[{"id":"reg-1","company_id":"company-1","branch_id":"11111111-2222-3333-4444-555555555555","warehouse_id":"wh-1","name":"Counter","mode":"retail","active":true,"version":1,"warehouse_name":"Main"}],"permissions":"#,
        );
        let port = pair_port(PairRec::new(200, &register_right, 200, ""));
        let shifts = run(port.list_shifts()).expect("matching register branch shifts");
        assert_eq!(shifts.registers.len(), 1);
        assert_eq!(shifts.registers[0].id, "reg-1");
        let port = pair_port(PairRec::new(403, sales_wrong, 200, ""));
        assert_eq!(run(port.list_sales(None)), Err(PosError::Forbidden));
        let context = erpx_client::Context::new(
            "company-1",
            "assign-1",
            1,
            1,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("test context");
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &sales_right, 200, ""),
        )
        .with_context(context)
        .with_context_user("user-1");
        assert!(run(port.list_sales(None)).is_ok());
        let headers = port.transport.gets()[0].2.clone();
        assert_eq!(head(&headers, "x-erpx-workspace-branch"), Some("main"));
        assert_eq!(head(&headers, "x-erpx-workspace-department"), Some("ops"));
    }

    #[test]
    fn http_home_destination_company_scope() {
        let shifts_wrong = r#"{"data":{"companyId":"company-9","userId":"user-1","branchId":"11111111-2222-3333-4444-555555555555","shifts":[{"id":"sh-1","register_name":"Counter","business_date":"2026-12-16","state":"open","opening_minor":10000}],"permissions":{"pos.sell":true,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main","branchId":"11111111-2222-3333-4444-555555555555"}}"#;
        let port = pair_port(PairRec::new(200, shifts_wrong, 200, ""));
        assert_eq!(
            run(port.list_shifts()),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        assert!(port.transport.gets()[0].1.contains("tab=shifts"));
        let shifts_right = shifts_wrong.replace("company-9", "company-1");
        let port = pair_port(PairRec::new(200, &shifts_right, 200, ""));
        let shifts = run(port.list_shifts()).expect("matching scope shifts");
        assert_eq!(shifts.items.len(), 1);
        assert_eq!(shifts.items[0].id, "sh-1");
        assert!(shifts.can_sell);
        assert!(!shifts.can_approve);
        let unscoped = r#"{"data":{"userId":"user-1","shifts":[{"id":"sh-1","register_name":"Counter","business_date":"2026-12-16","state":"open","opening_minor":10000}],"permissions":{"pos.sell":true,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, unscoped, 200, ""));
        assert_eq!(
            run(port.list_shifts()),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let port = pair_port(PairRec::new(403, shifts_wrong, 200, ""));
        assert_eq!(run(port.list_shifts()), Err(PosError::Forbidden));
        let kitchen_wrong = r#"{"data":{"companyId":"company-9","userId":"user-1","kitchen":[{"id":"k-1","state":"queued","product_name":"Pad Thai","quantity_milli":1000,"version":1}],"permissions":{"pos.sell":false,"pos.kitchen":true,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, kitchen_wrong, 200, ""));
        assert_eq!(
            run(port.list_kitchen()),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        assert!(port.transport.gets()[0]
            .1
            .contains("front-workspace?tab=kitchen"));
        let kitchen_right = kitchen_wrong.replace("company-9", "company-1");
        let port = pair_port(PairRec::new(200, &kitchen_right, 200, ""));
        let kitchen = run(port.list_kitchen()).expect("matching scope kitchen");
        assert_eq!(kitchen.items.len(), 1);
        assert_eq!(kitchen.items[0].id, "k-1");
        assert!(kitchen.can_kitchen);
        assert!(!kitchen.can_sell);
        let kitchen_unscoped = r#"{"data":{"userId":"user-1","kitchen":[{"id":"k-1","state":"queued","product_name":"Pad Thai","quantity_milli":1000,"version":1}],"permissions":{"pos.sell":false,"pos.kitchen":true,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, kitchen_unscoped, 200, ""));
        assert_eq!(
            run(port.list_kitchen()),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let port = pair_port(PairRec::new(403, kitchen_wrong, 200, ""));
        assert_eq!(run(port.list_kitchen()), Err(PosError::Forbidden));
    }

    #[test]
    fn http_front_home_context_identity_scope() {
        let mismatch = PosError::Unavailable(
            "workspace context mismatch".to_owned(),
        );
        let sales_ok = r#"{"data":{"companyId":"company-1","userId":"user-1","salesPage":{"items":[{"id":"s1","number":"S-1","state":"completed","total_minor":500,"currency":"THB","business_date":"2026-12-16"}],"nextCursor":null}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, sales_ok, 200, ""));
        let page = run(port.list_sales(None)).expect("matching identity sales");
        assert_eq!(page.items.len(), 1);
        assert!(port.transport.gets()[0].1.contains("tab=history"));
        for wrong in [
            sales_ok.replace(r#""userId":"user-1","salesPage""#, r#""userId":"user-9","salesPage""#),
            sales_ok.replace(
                r#""context":{"userId":"user-1""#,
                r#""context":{"userId":"user-9""#,
            ),
            sales_ok.replace(
                r#""companyId":"company-1","assignmentId""#,
                r#""companyId":"company-9","assignmentId""#,
            ),
            sales_ok.replace(r#""revision":1"#, r#""revision":2"#),
            sales_ok.replace(r#""assignmentVersion":1"#, r#""assignmentVersion":2"#),
            sales_ok.replace(
                r#""context":{"userId":"user-1","holdingId":"holding-1""#,
                r#""context":{"holdingId":"holding-1""#,
            ),
            sales_ok.replace(r#""revision":1"#, r#""revision":"1""#),
            sales_ok.replace(r#""revision":1"#, r#""revision":null"#),
            sales_ok.replace(r#""assignmentVersion":1"#, r#""assignmentVersion":"1""#),
            sales_ok.replace(
                r#""context":{"userId":"user-1""#,
                r#""context":{"userId":9"#,
            ),
            sales_ok.replace(r#""userId":"user-1","salesPage""#, r#""salesPage""#),
            sales_ok.replace(r#""holdingId":"holding-1","companyId""#, r#""companyId""#),
            sales_ok.replace(r#""holdingId":"holding-1""#, r#""holdingId":9"#),
            sales_ok.replace(
                r#","context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}"#,
                "",
            ),
        ] {
            let port = pair_port(PairRec::new(200, &wrong, 200, ""));
            assert_eq!(run(port.list_sales(None)), Err(mismatch.clone()));
            let port = pair_port(PairRec::new(200, &wrong, 200, ""));
            assert_eq!(run(port.search_sales("S-1")), Err(mismatch.clone()));
        }
        let wrong_assignment = sales_ok.replace(r#""assignmentId":"assign-1""#, r#""assignmentId":"assign-9""#);
        let port = pair_port(PairRec::new(200, &wrong_assignment, 200, ""));
        assert_eq!(run(port.list_sales(None)), Err(mismatch.clone()));
        let port = pair_port(PairRec::new(403, sales_ok, 200, ""));
        assert_eq!(run(port.list_sales(None)), Err(PosError::Forbidden));
        let shifts_ok = r#"{"data":{"companyId":"company-1","userId":"user-1","branchId":"11111111-2222-3333-4444-555555555555","shifts":[{"id":"sh-1","register_name":"Counter","business_date":"2026-12-16","state":"open","opening_minor":10000}],"permissions":{"pos.sell":true,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main","branchId":"11111111-2222-3333-4444-555555555555"}}"#;
        let port = pair_port(PairRec::new(200, shifts_ok, 200, ""));
        let shifts = run(port.list_shifts()).expect("matching identity shifts");
        assert_eq!(shifts.items.len(), 1);
        assert!(port.transport.gets()[0].1.contains("tab=shifts"));
        let shifts_wrong = shifts_ok.replace(r#""assignmentId":"assign-1""#, r#""assignmentId":"assign-9""#);
        let port = pair_port(PairRec::new(200, &shifts_wrong, 200, ""));
        assert_eq!(run(port.list_shifts()), Err(mismatch.clone()));
        let port = pair_port(PairRec::new(403, shifts_ok, 200, ""));
        assert_eq!(run(port.list_shifts()), Err(PosError::Forbidden));
        let port = pair_port(PairRec::new(200, shifts_ok, 200, ""));
        let got = run(port.get_shift("sh-1"))
            .expect("matching identity shift")
            .expect("some shift");
        assert_eq!(got.id, "sh-1");
        assert!(port.transport.gets()[0].1.contains("tab=shifts&shift=sh-1"));
        let port = pair_port(PairRec::new(200, &shifts_wrong, 200, ""));
        assert_eq!(run(port.get_shift("sh-1")), Err(mismatch.clone()));
        let port = pair_port(PairRec::new(403, shifts_ok, 200, ""));
        assert_eq!(run(port.get_shift("sh-1")), Err(PosError::Forbidden));
        let kitchen_ok = r#"{"data":{"companyId":"company-1","userId":"user-1","kitchen":[{"id":"k-1","state":"queued","product_name":"Pad Thai","quantity_milli":1000,"version":1}],"permissions":{"pos.sell":false,"pos.kitchen":true,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, kitchen_ok, 200, ""));
        let kitchen = run(port.list_kitchen()).expect("matching identity kitchen");
        assert_eq!(kitchen.items.len(), 1);
        assert!(port.transport.gets()[0]
            .1
            .contains("front-workspace?tab=kitchen"));
        let kitchen_wrong = kitchen_ok.replace(r#""context":{"userId":"user-1""#, r#""context":{"userId":"user-9""#);
        let port = pair_port(PairRec::new(200, &kitchen_wrong, 200, ""));
        assert_eq!(run(port.list_kitchen()), Err(mismatch.clone()));
        let kitchen_bad_revision = kitchen_ok.replace(r#""revision":1"#, r#""revision":"1""#);
        let port = pair_port(PairRec::new(200, &kitchen_bad_revision, 200, ""));
        assert_eq!(run(port.list_kitchen()), Err(mismatch.clone()));
        let shifts_bad_revision = shifts_ok.replace(r#""revision":1"#, r#""revision":"1""#);
        let port = pair_port(PairRec::new(200, &shifts_bad_revision, 200, ""));
        assert_eq!(run(port.list_shifts()), Err(mismatch.clone()));
        let port = pair_port(PairRec::new(403, kitchen_ok, 200, ""));
        assert_eq!(run(port.list_kitchen()), Err(PosError::Forbidden));
    }

    #[test]
    fn http_today_kitchen_list_branch_and_department_scope() {
        let base = r#"{"data":{"companyId":"company-1","userId":"user-1","kitchen":[{"id":"k-1","state":"queued","product_name":"Pad Thai","quantity_milli":1000,"version":1}],"permissions":{"pos.sell":false,"pos.kitchen":true,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main","branchId":"11111111-2222-3333-4444-555555555555","departmentSlug":null}}"#;
        let data_branch_id_shaped = base.replace(
            r#""companyId":"company-1""#,
            r#""companyId":"company-1","branchId":"branch-1""#,
        );
        let port = pair_port(PairRec::new(200, &data_branch_id_shaped, 200, ""));
        let kitchen = run(port.list_kitchen()).expect("id-shaped data branch kitchen");
        assert_eq!(kitchen.items.len(), 1);
        assert_eq!(kitchen.items[0].id, "k-1");
        let context_branch_wrong =
            base.replace(r#""branchSlug":"main""#, r#""branchSlug":"other""#);
        let port = pair_port(PairRec::new(200, &context_branch_wrong, 200, ""));
        assert_eq!(
            run(port.list_kitchen()),
            Err(PosError::Unavailable("workspace branch mismatch".to_owned()))
        );
        assert!(port.transport.gets()[0]
            .1
            .contains("front-workspace?tab=kitchen"));
        let context = erpx_client::Context::new(
            "company-1",
            "assign-1",
            1,
            1,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("test context");
        let department_wrong =
            base.replace(r#""departmentSlug":null"#, r#""departmentSlug":"sales""#);
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &department_wrong, 200, ""),
        )
        .with_context(context.clone())
        .with_context_user("user-1");
        assert_eq!(
            run(port.list_kitchen()),
            Err(PosError::Unavailable(
                "workspace department mismatch".to_owned()
            ))
        );
        let matching = base
            .replace(
                r#""companyId":"company-1""#,
                r#""companyId":"company-1","branchId":"11111111-2222-3333-4444-555555555555""#,
            )
            .replace(r#""departmentSlug":null"#, r#""departmentSlug":"ops""#);
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &matching, 200, ""),
        )
        .with_context(context)
        .with_context_user("user-1");
        let kitchen = run(port.list_kitchen()).expect("matching branch and department kitchen");
        assert_eq!(kitchen.items.len(), 1);
        assert_eq!(kitchen.items[0].id, "k-1");
        assert!(kitchen.can_kitchen);
        let headers = port.transport.gets()[0].2.clone();
        assert_eq!(head(&headers, "x-erpx-workspace-department"), Some("ops"));
        let port = pair_port(PairRec::new(403, &matching, 200, ""));
        assert_eq!(run(port.list_kitchen()), Err(PosError::Forbidden));
    }

    #[test]
    fn http_front_desk_record_company_scope() {
        let receipt = r#"{"schema":1,"saleId":"sale-1","number":"S-1","currency":"THB","lines":[],"payments":[],"discountMinor":0,"subtotalMinor":500,"taxMinor":0,"totalMinor":500}"#;
        let wrong_receipt =
            format!(r#"{{"data":{{"companyId":"company-9","receipt":{receipt}}}}}"#);
        let port = pair_port(PairRec::new(200, &wrong_receipt, 200, ""));
        assert_eq!(
            run(port.get_receipt("sale-1")),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let right_receipt = format!(
            r#"{{"data":{{"companyId":"company-1","userId":"user-1","permissions":{{"pos.sell":true,"pos.read":true}},"receipt":{receipt}}},"context":{{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}}}"#
        );
        let port = pair_port(PairRec::new(200, &right_receipt, 200, ""));
        let snapshot = run(port.get_receipt("sale-1"))
            .expect("matching scope receipt")
            .expect("some receipt");
        assert_eq!(snapshot.sale_id, "sale-1");
        let refunds = r#"{"data":{"companyId":"company-9","refunds":[{"id":"r-1","sale_id":"sale-1","state":"requested","amount_minor":100,"version":1}]}}"#;
        let port = pair_port(PairRec::new(200, refunds, 200, ""));
        assert_eq!(
            port.refunds_of("sale-1"),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let refunds = r#"{"data":{"companyId":"company-1","userId":"user-1","refunds":[{"id":"r-1","sale_id":"sale-1","state":"requested","amount_minor":100,"version":1}]},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, &refunds, 200, ""));
        assert_eq!(
            port.refunds_of("sale-1")
                .expect("matching scope refunds")
                .len(),
            1
        );
        let key = "b".repeat(64);
        let initial = r#"{"data":{"companyId":"company-9","available":true,"currency":"THB","documentCurrency":"THB","contextKey":"KEY","unavailableReason":null,"canPrepare":true,"selection":{"warehouseId":null,"productId":null,"countDate":null},"readiness":{"postingConfigured":true,"varianceAccountAvailable":true,"postingPeriodAvailable":true},"warehouses":[],"branches":[],"products":[],"record":{"sourceKind":"pos-initial-physical-stock-count","id":"cnt-1","number":"CNT-1","status":"draft","version":1,"countDate":"2026-12-18","journalId":null,"lots":[],"decisions":[]}}}"#
            .replace("KEY", &key);
        let context =
            erpx_client::Context::new("company-1", "assign-1", 1, 1, None, None)
                .expect("test context");
        let port = seat_port(&initial, "{}").with_context(context.clone());
        assert_eq!(
            run(port.get_initial_record("cnt-1")),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let initial = initial.replace("company-9", "company-1");
        let port = seat_port(&initial, "{}").with_context(context);
        let page = run(port.get_initial_record("cnt-1")).expect("matching scope initial");
        assert_eq!(page.record.expect("some record").id, "cnt-1");
    }

    #[test]
    fn http_front_desk_record_branch_department_scope() {
        let receipt = r#"{"schema":1,"saleId":"sale-1","number":"S-1","currency":"THB","lines":[],"payments":[],"discountMinor":0,"subtotalMinor":500,"taxMinor":0,"totalMinor":500}"#;
        let base = format!(r#"{{"data":{{"companyId":"company-1","userId":"user-1","permissions":{{"pos.sell":true,"pos.read":true}},"receipt":{receipt}}},"context":{{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main","departmentSlug":"ops"}}}}"#);
        let context = erpx_client::Context::new(
            "company-1",
            "assign-1",
            1,
            1,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("test context");
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &base, 200, ""),
        )
        .with_context(context.clone())
        .with_context_user("user-1");
        let snapshot = run(port.get_receipt("sale-1"))
            .expect("matching scope receipt")
            .expect("some receipt");
        assert_eq!(snapshot.sale_id, "sale-1");
        assert!(port
            .transport
            .gets()[0]
            .1
            .contains("front-workspace?sale=sale-1"));
        let wrong_department =
            base.replace(r#""departmentSlug":"ops""#, r#""departmentSlug":"sales""#);
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &wrong_department, 200, ""),
        )
        .with_context(context.clone())
        .with_context_user("user-1");
        assert_eq!(
            run(port.get_receipt("sale-1")),
            Err(PosError::Unavailable(
                "workspace department mismatch".to_owned()
            ))
        );
        let wrong_branch =
            base.replace(r#""branchSlug":"main""#, r#""branchSlug":"other""#);
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &wrong_branch, 200, ""),
        )
        .with_context(context.clone())
        .with_context_user("user-1");
        assert_eq!(
            run(port.get_receipt("sale-1")),
            Err(PosError::Unavailable(
                "workspace branch mismatch".to_owned()
            ))
        );
        let wrong_company =
            base.replace(r#""companyId":"company-1""#, r#""companyId":"company-9""#);
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &wrong_company, 200, ""),
        )
        .with_context(context.clone())
        .with_context_user("user-1");
        assert_eq!(
            run(port.get_receipt("sale-1")),
            Err(PosError::Unavailable(
                "workspace company mismatch".to_owned()
            ))
        );
        let missing_company = base.replace(
            r#""companyId":"company-1","userId":"user-1","permissions""#,
            r#""userId":"user-1","permissions""#,
        );
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &missing_company, 200, ""),
        )
        .with_context(context.clone())
        .with_context_user("user-1");
        assert_eq!(
            run(port.get_receipt("sale-1")),
            Err(PosError::Unavailable(
                "workspace company mismatch".to_owned()
            ))
        );
        let wrong_record =
            base.replace(r#""saleId":"sale-1""#, r#""saleId":"sale-2""#);
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &wrong_record, 200, ""),
        )
        .with_context(context.clone())
        .with_context_user("user-1");
        assert_eq!(
            run(port.get_receipt("sale-1")),
            Err(PosError::Unavailable("receipt sale mismatch".to_owned()))
        );
        let wrong_user = base.replace(
            r#""context":{"userId":"user-1""#,
            r#""context":{"userId":"user-9""#,
        );
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &wrong_user, 200, ""),
        )
        .with_context(context.clone())
        .with_context_user("user-1");
        assert_eq!(
            run(port.get_receipt("sale-1")),
            Err(PosError::Unavailable(
                "workspace context mismatch".to_owned()
            ))
        );
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, &base, 200, ""),
        )
        .with_context(context.clone())
        .with_context_user("user-1");
        assert_eq!(
            run(port.get_receipt("")),
            Err(PosError::Invalid("sale id is required".into()))
        );
        let refunds = r#"{"data":{"companyId":"company-1","userId":"user-1","refunds":[{"id":"r-1","sale_id":"sale-1","state":"requested","amount_minor":100,"version":1}]},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main","departmentSlug":"sales"}}"#;
        let port = HttpPosPort::new(
            "http://pos.test",
            "acme",
            Vec::new(),
            PairRec::new(200, refunds, 200, ""),
        )
        .with_context(context)
        .with_context_user("user-1");
        assert_eq!(
            port.refunds_of("sale-1"),
            Err(PosError::Unavailable(
                "workspace department mismatch".to_owned()
            ))
        );
    }

    #[test]
    fn http_ticket_room_charge_entitlement_fail_closed() {
        let base = r#"{"data":{"companyId":"company-1","userId":"user-1","sale":{"id":"sale-1","number":"S-1","state":"open","total_minor":500,"currency":"THB","business_date":"2026-12-16"},"lines":[],"payments":[],"shifts":[],"permissions":{}"#;
        let enabled = format!(r#"{base},"entitlements":{{"packageEnforced":true,"roomChargeEnabled":true}}}},"context":{{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}}}"#);
        let port = pair_port(PairRec::new(200, &enabled, 200, ""));
        let ticket = run(port.get_ticket("sale-1"))
            .expect("enabled ticket")
            .expect("some ticket");
        assert!(ticket.room_charge_enabled);
        let absent = format!(r#"{base}}},"context":{{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}}}"#);
        let port = pair_port(PairRec::new(200, &absent, 200, ""));
        let ticket = run(port.get_ticket("sale-1"))
            .expect("absent ticket")
            .expect("some ticket");
        assert!(!ticket.room_charge_enabled);
        let malformed = format!(r#"{base},"entitlements":{{"packageEnforced":true,"roomChargeEnabled":"yes"}}}},"context":{{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}}}"#);
        let port = pair_port(PairRec::new(200, &malformed, 200, ""));
        let ticket = run(port.get_ticket("sale-1"))
            .expect("malformed ticket")
            .expect("some ticket");
        assert!(!ticket.room_charge_enabled);
    }

    #[test]
    fn cashier_record_target_maps_only_pos_overview_kinds() {
        assert_eq!(
            cashier_record_target("pos", "pos_sale", "overview"),
            Ok(CashierRecordTarget::Sale)
        );
        assert_eq!(
            cashier_record_target("pos", "pos_sale", ""),
            Ok(CashierRecordTarget::Sale)
        );
        assert_eq!(
            cashier_record_target("pos", "pos_shift", "overview"),
            Ok(CashierRecordTarget::Shift)
        );
        assert_eq!(
            cashier_record_target("pos", "pos_receipt", "overview"),
            Ok(CashierRecordTarget::Receipt)
        );
        assert_eq!(
            cashier_record_target("pos", "pos_day_report", "overview"),
            Ok(CashierRecordTarget::DayReport)
        );
        assert_eq!(
            cashier_record_target("pos", "pos_initial_stock", "overview"),
            Ok(CashierRecordTarget::InitialStock)
        );
        for (app, kind, section) in [
            ("pms", "pos_sale", "overview"),
            ("pms", "pms_record", "overview"),
            ("pos", "pms_record", "overview"),
            ("pos", "pms_entry", "overview"),
            ("pos", "pos_sale", "details"),
            ("pos", "pos_sale", "Overview"),
            ("pos", "POS_SALE", "overview"),
            ("pos", " pos_sale", "overview"),
            ("pos", "", "overview"),
            ("", "pos_sale", "overview"),
        ] {
            assert_eq!(
                cashier_record_target(app, kind, section),
                Err(PosError::NotFound),
                "must be not found: {app:?} {kind:?} {section:?}"
            );
        }
        assert!(can_cashier_record(&["pos.sell".to_owned()]));
        assert!(can_cashier_record(&["pos.read".to_owned()]));
        assert!(!can_cashier_record(&["pos.kitchen".to_owned()]));
        assert!(!can_cashier_record(&["pms.cashier".to_owned()]));
        assert!(!can_cashier_record(&[]));
    }

    #[test]
    fn http_get_cashier_record_pins_pos_kinds_and_gates_sale() {
        let sale_body = r#"{"data":{"companyId":"company-1","userId":"user-1","sale":{"id":"sale-1","number":"S-1","state":"open","total_minor":500,"currency":"THB","business_date":"2026-12-16"},"lines":[],"payments":[],"shifts":[],"permissions":{"pos.sell":true,"pos.read":false,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, sale_body, 200, ""));
        let record = run(port.get_cashier_record("pos", "pos_sale", "overview", "sale-1"))
            .expect("cashier sale")
            .expect("pinned sale");
        match record {
            CashierRecord::Sale(ticket) => {
                assert_eq!(ticket.sale.id, "sale-1");
                assert!(ticket.can_sell);
                assert!(!ticket.can_read);
            }
            other => panic!("expected sale, got {other:?}"),
        }
        let port = pair_port(PairRec::new(200, sale_body, 200, ""));
        let record = run(port.get_cashier_record("pos", "pos_sale", "", "sale-1"))
            .expect("empty-section cashier sale")
            .expect("pinned sale");
        match record {
            CashierRecord::Sale(ticket) => assert_eq!(ticket.sale.id, "sale-1"),
            other => panic!("expected sale, got {other:?}"),
        }
        let denied_body = sale_body.replace(r#""pos.sell":true"#, r#""pos.sell":false"#);
        let port = pair_port(PairRec::new(200, &denied_body, 200, ""));
        assert_eq!(
            run(port.get_cashier_record("pos", "pos_sale", "overview", "sale-1"))
                .expect("denied sale"),
            None
        );
        let read_body = denied_body.replace(r#""pos.read":false"#, r#""pos.read":true"#);
        let port = pair_port(PairRec::new(200, &read_body, 200, ""));
        let record = run(port.get_cashier_record("pos", "pos_sale", "overview", "sale-1"))
            .expect("read-only sale")
            .expect("pinned read-only sale");
        match record {
            CashierRecord::Sale(ticket) => {
                assert!(!ticket.can_sell);
                assert!(ticket.can_read);
            }
            other => panic!("expected sale, got {other:?}"),
        }
        let approve_body =
            denied_body.replace(r#""pos.approve":false"#, r#""pos.approve":true"#);
        let port = pair_port(PairRec::new(200, &approve_body, 200, ""));
        assert_eq!(
            run(port.get_cashier_record("pos", "pos_sale", "overview", "sale-1"))
                .expect("approve-only sale"),
            None
        );
        let shifts_ok = r#"{"data":{"companyId":"company-1","userId":"user-1","branchId":"11111111-2222-3333-4444-555555555555","shifts":[{"id":"sh-1","register_name":"Counter","business_date":"2026-12-16","state":"open","opening_minor":10000}],"permissions":{"pos.sell":true,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main","branchId":"11111111-2222-3333-4444-555555555555"}}"#;
        let port = pair_port(PairRec::new(200, shifts_ok, 200, ""));
        let record = run(port.get_cashier_record("pos", "pos_shift", "overview", "sh-1"))
            .expect("cashier shift")
            .expect("pinned shift");
        match record {
            CashierRecord::Shift(shift) => assert_eq!(shift.id, "sh-1"),
            other => panic!("expected shift, got {other:?}"),
        }
        let receipt_ok = r#"{"data":{"companyId":"company-1","userId":"user-1","permissions":{"pos.sell":true,"pos.read":true},"receipt":{"schema":1,"saleId":"sale-1","number":"S-1","currency":"THB","businessDate":"2026-12-16","issuer":{"companyName":"Acme Co","registerName":"Front"},"customer":{"name":"Nida"},"lines":[],"payments":[],"discountMinor":0,"subtotalMinor":0,"taxMinor":0,"totalMinor":0,"roomCharge":null}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main","departmentSlug":null}}"#;
        let port = pair_port(PairRec::new(200, receipt_ok, 200, ""));
        let record = run(port.get_cashier_record("pos", "pos_receipt", "overview", "sale-1"))
            .expect("cashier receipt")
            .expect("pinned receipt");
        match record {
            CashierRecord::Receipt(snapshot) => assert_eq!(snapshot.sale_id, "sale-1"),
            other => panic!("expected receipt, got {other:?}"),
        }
        let close_row = |id: &str| {
            format!(
                r#"{{"id":"{id}","company_id":"company-1","branch_id":"main","business_date":"2026-12-16","currency":"THB","state":"prepared","prepared_by":"user-1","confirmed_by":null,"version":1}}"#
            )
        };
        let short_closes = format!(r#"{{"rows":[{}]}}"#, close_row("dc-1"));
        let port = pair_port(PairRec::new(200, "", 200, &short_closes));
        assert_eq!(
            run(port.get_cashier_record("pos", "pos_day_report", "overview", "dc-missing"))
                .expect("short closes miss"),
            None
        );
        let saturated_closes = format!(
            r#"{{"rows":[{}]}}"#,
            (0..90)
                .map(|index| close_row(&format!("dc-{index}")))
                .collect::<Vec<_>>()
                .join(",")
        );
        let port = pair_port(PairRec::new(200, "", 200, &saturated_closes));
        assert!(matches!(
            run(port.get_cashier_record("pos", "pos_day_report", "overview", "dc-missing")),
            Err(PosError::Unavailable(_))
        ));
        let port = pair_port(PairRec::new(200, shifts_ok, 200, ""));
        for (app, kind, section) in [
            ("pms", "pms_record", "overview"),
            ("pos", "pms_record", "overview"),
            ("pos", "pos_sale", "details"),
        ] {
            assert_eq!(
                run(port.get_cashier_record(app, kind, section, "sale-1")),
                Err(PosError::NotFound),
                "must be not found without fetch: {app:?} {kind:?} {section:?}"
            );
        }
        assert!(matches!(
            run(port.get_cashier_record("pos", "pos_shift", "overview", "")),
            Err(PosError::Invalid(_))
        ));
        assert!(
            port.transport.gets().is_empty(),
            "rejected route must not reach transport"
        );
    }

    #[test]
    fn http_get_cashier_record_shift_branch_scope() {
        let wrong_branch = r#"{"data":{"companyId":"company-1","userId":"user-1","branchId":"11111111-2222-3333-4444-555555555555","shifts":[{"id":"sh-1","register_name":"Counter","business_date":"2026-12-16","state":"open","opening_minor":10000}],"permissions":{"pos.sell":true,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"other","branchId":"11111111-2222-3333-4444-555555555555"}}"#;
        let port = pair_port(PairRec::new(200, wrong_branch, 200, ""));
        assert_eq!(
            run(port.get_cashier_record("pos", "pos_shift", "overview", "sh-1")),
            Err(PosError::Unavailable(
                "workspace branch mismatch".to_owned()
            ))
        );
        let right_branch =
            wrong_branch.replace(r#""branchSlug":"other""#, r#""branchSlug":"main""#);
        let port = pair_port(PairRec::new(200, &right_branch, 200, ""));
        let record = run(port.get_cashier_record("pos", "pos_shift", "overview", "sh-1"))
            .expect("matching branch cashier shift")
            .expect("pinned shift");
        match record {
            CashierRecord::Shift(shift) => assert_eq!(shift.id, "sh-1"),
            other => panic!("expected shift, got {other:?}"),
        }
        let top_branch_wrong = right_branch.replace(
            r#""userId":"user-1","branchId":"11111111-2222-3333-4444-555555555555""#,
            r#""userId":"user-1","branchId":"22222222-3333-4444-5555-666666666666""#,
        );
        let port = pair_port(PairRec::new(200, &top_branch_wrong, 200, ""));
        assert_eq!(
            run(port.get_cashier_record("pos", "pos_shift", "overview", "sh-1")),
            Err(PosError::Unavailable(
                "workspace branch mismatch".to_owned()
            ))
        );
    }

    #[test]
    fn http_get_receipt_gates_on_sell_or_read() {
        let receipt_ok = r#"{"data":{"companyId":"company-1","userId":"user-1","permissions":{"pos.sell":false,"pos.read":true,"pos.approve":false},"receipt":{"schema":1,"saleId":"sale-1","number":"S-1","currency":"THB","businessDate":"2026-12-16","issuer":{"companyName":"Acme Co","registerName":"Front"},"customer":{"name":"Nida"},"lines":[],"payments":[],"discountMinor":0,"subtotalMinor":0,"taxMinor":0,"totalMinor":0,"roomCharge":null}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main","departmentSlug":null}}"#;
        let port = pair_port(PairRec::new(200, receipt_ok, 200, ""));
        let snapshot = run(port.get_receipt("sale-1"))
            .expect("read receipt")
            .expect("pinned receipt");
        assert_eq!(snapshot.sale_id, "sale-1");
        assert!(!snapshot.room_charge);
        let sell_ok = receipt_ok.replace(
            r#""pos.sell":false,"pos.read":true"#,
            r#""pos.sell":true,"pos.read":false"#,
        );
        let port = pair_port(PairRec::new(200, &sell_ok, 200, ""));
        assert!(
            run(port.get_receipt("sale-1"))
                .expect("sell receipt")
                .is_some()
        );
        let denied = receipt_ok.replace(r#""pos.read":true"#, r#""pos.read":false"#);
        let port = pair_port(PairRec::new(200, &denied, 200, ""));
        assert_eq!(
            run(port.get_receipt("sale-1")).expect("denied receipt"),
            None
        );
        let port = pair_port(PairRec::new(200, &denied, 200, ""));
        assert_eq!(
            run(port.get_cashier_record("pos", "pos_receipt", "overview", "sale-1"))
                .expect("denied cashier receipt"),
            None
        );
        let room_charge = receipt_ok.replace(
            r#""roomCharge":null"#,
            r#""roomCharge":{"guest_account_entry_id":"gae-1"}"#,
        );
        let port = pair_port(PairRec::new(200, &room_charge, 200, ""));
        assert!(
            run(port.get_receipt("sale-1"))
                .expect("room-charge receipt")
                .expect("pinned receipt")
                .room_charge
        );
        let false_room_charge =
            receipt_ok.replace(r#""roomCharge":null"#, r#""roomCharge":false"#);
        let port = pair_port(PairRec::new(200, &false_room_charge, 200, ""));
        assert!(
            !run(port.get_receipt("sale-1"))
                .expect("false room-charge receipt")
                .expect("pinned receipt")
                .room_charge
        );
    }

    #[test]
    fn housekeeping_record_target_denies_pos_context_without_kinds() {
        for (app, branch, department, kind, section) in [
            ("pos", "main", "front", "pms_record", "overview"),
            ("pos", "main", "front", "pms_entry", "overview"),
            ("pos", "main", "front", "pms_hotel_sources", "overview"),
            ("pos", "main", "front", "pms_hotel_record", "overview"),
            ("pos", "main", "front", "pos_sale", "overview"),
            ("pos", "main", "front", "pos_shift", "overview"),
            ("pos", "main", "front", "pms_record", "details"),
            ("pos", "main", "front", "pms_record", ""),
            ("pos", "main", "front", "", "overview"),
            ("pos", "", "front", "pms_record", "overview"),
            ("pos", "main", "", "pms_record", "overview"),
            ("pms", "main", "front", "pms_record", "overview"),
            ("", "main", "front", "pms_record", "overview"),
        ] {
            assert_eq!(
                housekeeping_record_target(app, branch, department, kind, section),
                Err(PosError::NotFound),
                "must be not found: {app:?} {branch:?} {department:?} {kind:?} {section:?}"
            );
        }
    }

    #[test]
    fn http_get_housekeeping_record_denies_before_transport() {
        let port = pair_port(PairRec::new(200, "{}", 200, ""));
        for (app, branch, department, kind, section, id) in [
            ("pos", "main", "front", "pms_record", "overview", "rec-1"),
            ("pos", "main", "front", "pms_entry", "overview", "rec-1"),
            ("pos", "main", "front", "pms_hotel_sources", "overview", "rec-1"),
            ("pos", "main", "front", "pms_hotel_record", "overview", "rec-1"),
            ("pos", "main", "front", "pos_sale", "overview", "sale-1"),
            ("pos", "main", "front", "pms_record", "details", "rec-1"),
            ("pos", "", "front", "pms_record", "overview", "rec-1"),
            ("pos", "main", "", "pms_record", "overview", "rec-1"),
            ("pos", "main", "front", "pms_record", "overview", ""),
            ("pms", "main", "front", "pms_record", "overview", "rec-1"),
        ] {
            assert_eq!(
                run(port.get_housekeeping_record(
                    app, branch, department, kind, section, id,
                )),
                Err(PosError::NotFound),
                "must be not found without fetch: {app:?} {branch:?} {department:?} {kind:?} {section:?} {id:?}"
            );
        }
        assert!(
            port.transport.gets().is_empty(),
            "rejected route must not reach transport"
        );
        assert!(
            port.transport.posts().is_empty(),
            "rejected route must not reach transport"
        );
    }

    #[test]
    fn front_desk_record_target_maps_only_pos_overview_kinds() {
        assert_eq!(
            front_desk_record_target("pos", "pos_sale", "overview"),
            Ok(FrontDeskRecordTarget::Sale)
        );
        assert_eq!(
            front_desk_record_target("pos", "pos_sale", ""),
            Ok(FrontDeskRecordTarget::Sale)
        );
        assert_eq!(
            front_desk_record_target("pos", "pos_shift", "overview"),
            Ok(FrontDeskRecordTarget::Shift)
        );
        assert_eq!(
            front_desk_record_target("pos", "pos_receipt", "overview"),
            Ok(FrontDeskRecordTarget::Receipt)
        );
        assert_eq!(
            front_desk_record_target("pos", "pos_day_report", "overview"),
            Ok(FrontDeskRecordTarget::DayReport)
        );
        assert_eq!(
            front_desk_record_target("pos", "pos_initial_stock", "overview"),
            Ok(FrontDeskRecordTarget::InitialStock)
        );
        for (app, kind, section) in [
            ("pms", "pos_sale", "overview"),
            ("pms", "pms_record", "overview"),
            ("pos", "pms_record", "overview"),
            ("pos", "pms_entry", "overview"),
            ("pos", "pos_sale", "details"),
            ("pos", "pos_sale", "Overview"),
            ("pos", "POS_SALE", "overview"),
            ("pos", "", "overview"),
            ("", "pos_sale", "overview"),
        ] {
            assert_eq!(
                front_desk_record_target(app, kind, section),
                Err(PosError::NotFound),
                "must be not found: {app:?} {kind:?} {section:?}"
            );
        }
        assert!(can_front_desk_record(&["pos.sell".to_owned()]));
        assert!(can_front_desk_record(&["pos.read".to_owned()]));
        assert!(!can_front_desk_record(&["pos.kitchen".to_owned()]));
        assert!(!can_front_desk_record(&["pms.cashier".to_owned()]));
        assert!(!can_front_desk_record(&[]));
    }

    #[test]
    fn http_get_front_desk_record_pins_pos_kinds_and_gates_sale() {
        let sale_body = r#"{"data":{"companyId":"company-1","userId":"user-1","sale":{"id":"sale-1","number":"S-1","state":"open","total_minor":500,"currency":"THB","business_date":"2026-12-16"},"lines":[],"payments":[],"shifts":[],"permissions":{"pos.sell":true,"pos.read":false,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, sale_body, 200, ""));
        let record = run(port.get_front_desk_record("pos", "pos_sale", "overview", "sale-1"))
            .expect("front-desk sale")
            .expect("pinned sale");
        match record {
            FrontDeskRecord::Sale(ticket) => {
                assert_eq!(ticket.sale.id, "sale-1");
                assert!(ticket.can_sell);
                assert!(!ticket.can_read);
            }
            other => panic!("expected sale, got {other:?}"),
        }
        let port = pair_port(PairRec::new(200, sale_body, 200, ""));
        let record = run(port.get_front_desk_record("pos", "pos_sale", "", "sale-1"))
            .expect("empty-section front-desk sale")
            .expect("pinned sale");
        match record {
            FrontDeskRecord::Sale(ticket) => assert_eq!(ticket.sale.id, "sale-1"),
            other => panic!("expected sale, got {other:?}"),
        }
        let denied_body = sale_body.replace(r#""pos.sell":true"#, r#""pos.sell":false"#);
        let port = pair_port(PairRec::new(200, &denied_body, 200, ""));
        assert_eq!(
            run(port.get_front_desk_record("pos", "pos_sale", "overview", "sale-1"))
                .expect("denied sale"),
            None
        );
        let shifts_ok = r#"{"data":{"companyId":"company-1","userId":"user-1","branchId":"11111111-2222-3333-4444-555555555555","shifts":[{"id":"sh-1","register_name":"Counter","business_date":"2026-12-16","state":"open","opening_minor":10000}],"permissions":{"pos.sell":true,"pos.approve":false}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main","branchId":"11111111-2222-3333-4444-555555555555"}}"#;
        let port = pair_port(PairRec::new(200, shifts_ok, 200, ""));
        let record = run(port.get_front_desk_record("pos", "pos_shift", "overview", "sh-1"))
            .expect("front-desk shift")
            .expect("pinned shift");
        match record {
            FrontDeskRecord::Shift(shift) => assert_eq!(shift.id, "sh-1"),
            other => panic!("expected shift, got {other:?}"),
        }
        let port = pair_port(PairRec::new(200, "{}", 200, ""));
        for (app, kind, section) in [
            ("pms", "pms_record", "overview"),
            ("pos", "pms_record", "overview"),
            ("pos", "pos_sale", "details"),
        ] {
            assert_eq!(
                run(port.get_front_desk_record(app, kind, section, "sale-1")),
                Err(PosError::NotFound),
                "must be not found without fetch: {app:?} {kind:?} {section:?}"
            );
        }
        assert!(matches!(
            run(port.get_front_desk_record("pos", "pos_shift", "overview", "")),
            Err(PosError::Invalid(_))
        ));
        assert!(
            port.transport.gets().is_empty(),
            "rejected route must not reach transport"
        );
    }

    #[test]
    fn rooms_and_night_audit_record_targets_deny_pos_context_without_kinds() {
        for (app, branch, department, kind, section) in [
            ("pos", "main", "front", "pms_record", "overview"),
            ("pos", "main", "front", "pms_entry", "overview"),
            ("pos", "main", "front", "pms_hotel_sources", "overview"),
            ("pos", "main", "front", "pms_hotel_record", "overview"),
            ("pos", "main", "front", "pos_sale", "overview"),
            ("pos", "main", "front", "pos_shift", "overview"),
            ("pos", "main", "front", "pms_record", "details"),
            ("pos", "main", "front", "pms_record", ""),
            ("pos", "main", "front", "", "overview"),
            ("pos", "", "front", "pms_record", "overview"),
            ("pos", "main", "", "pms_record", "overview"),
            ("pms", "main", "front", "pms_record", "overview"),
            ("", "main", "front", "pms_record", "overview"),
        ] {
            assert_eq!(
                rooms_record_target(app, branch, department, kind, section),
                Err(PosError::NotFound),
                "must be not found: {app:?} {branch:?} {department:?} {kind:?} {section:?}"
            );
            assert_eq!(
                night_audit_record_target(app, branch, department, kind, section),
                Err(PosError::NotFound),
                "must be not found: {app:?} {branch:?} {department:?} {kind:?} {section:?}"
            );
        }
    }

    #[test]
    fn http_get_rooms_and_night_audit_records_deny_before_transport() {
        let port = pair_port(PairRec::new(200, "{}", 200, ""));
        for (app, branch, department, kind, section, id) in [
            ("pos", "main", "front", "pms_record", "overview", "rec-1"),
            ("pos", "main", "front", "pms_entry", "overview", "rec-1"),
            ("pos", "main", "front", "pos_sale", "overview", "sale-1"),
            ("pos", "main", "front", "pms_record", "details", "rec-1"),
            ("pos", "", "front", "pms_record", "overview", "rec-1"),
            ("pos", "main", "", "pms_record", "overview", "rec-1"),
            ("pos", "main", "front", "pms_record", "overview", ""),
            ("pms", "main", "front", "pms_record", "overview", "rec-1"),
        ] {
            assert_eq!(
                run(port.get_rooms_record(app, branch, department, kind, section, id)),
                Err(PosError::NotFound),
                "must be not found without fetch: {app:?} {branch:?} {department:?} {kind:?} {section:?} {id:?}"
            );
            assert_eq!(
                run(port.get_night_audit_record(
                    app, branch, department, kind, section, id,
                )),
                Err(PosError::NotFound),
                "must be not found without fetch: {app:?} {branch:?} {department:?} {kind:?} {section:?} {id:?}"
            );
        }
        assert!(
            port.transport.gets().is_empty(),
            "rejected route must not reach transport"
        );
        assert!(
            port.transport.posts().is_empty(),
            "rejected route must not reach transport"
        );
    }

    #[test]
    fn branch_rooms_record_target_denies_pos_context_without_kinds() {
        for (app, branch, kind, section) in [
            ("pos", "main", "pms_record", "overview"),
            ("pos", "main", "pms_entry", "overview"),
            ("pos", "main", "pms_hotel_sources", "overview"),
            ("pos", "main", "pms_hotel_record", "overview"),
            ("pos", "main", "pos_sale", "overview"),
            ("pos", "main", "pos_shift", "overview"),
            ("pos", "main", "pms_record", "details"),
            ("pos", "main", "pms_record", ""),
            ("pos", "main", "", "overview"),
            ("pos", "", "pms_record", "overview"),
            ("pos", "", "pos_sale", "overview"),
            ("pms", "main", "pms_record", "overview"),
            ("", "main", "pms_record", "overview"),
        ] {
            assert_eq!(
                branch_rooms_record_target(app, branch, kind, section),
                Err(PosError::NotFound),
                "must be not found: {app:?} {branch:?} {kind:?} {section:?}"
            );
        }
        assert!(can_branch_rooms_record(&["pos.sell".to_owned()]));
        assert!(can_branch_rooms_record(&["pos.read".to_owned()]));
        assert!(!can_branch_rooms_record(&["pos.kitchen".to_owned()]));
        assert!(!can_branch_rooms_record(&["pms.frontdesk".to_owned()]));
        assert!(!can_branch_rooms_record(&[]));
    }

    #[test]
    fn http_get_branch_rooms_record_denies_before_transport() {
        let port = pair_port(PairRec::new(200, "{}", 200, ""));
        for (app, branch, kind, section, id) in [
            ("pos", "main", "pms_record", "overview", "rec-1"),
            ("pos", "main", "pms_entry", "overview", "rec-1"),
            ("pos", "main", "pms_hotel_record", "overview", "rec-1"),
            ("pos", "main", "pos_sale", "overview", "sale-1"),
            ("pos", "main", "pms_record", "details", "rec-1"),
            ("pos", "main", "pms_record", "", "rec-1"),
            ("pos", "", "pms_record", "overview", "rec-1"),
            ("pos", "main", "pms_record", "overview", ""),
            ("pms", "main", "pms_record", "overview", "rec-1"),
        ] {
            assert_eq!(
                run(port.get_branch_rooms_record(app, branch, kind, section, id)),
                Err(PosError::NotFound),
                "must be not found without fetch: {app:?} {branch:?} {kind:?} {section:?} {id:?}"
            );
        }
        assert!(
            port.transport.gets().is_empty(),
            "rejected route must not reach transport"
        );
        assert!(
            port.transport.posts().is_empty(),
            "rejected route must not reach transport"
        );
    }

    #[test]
    fn today_record_target_denies_pos_context_without_kinds() {
        for (app, branch, kind, section) in [
            ("pos", "main", "pms_record", "overview"),
            ("pos", "main", "pms_entry", "overview"),
            ("pos", "main", "pms_hotel_sources", "overview"),
            ("pos", "main", "pms_hotel_record", "overview"),
            ("pos", "main", "pos_sale", "overview"),
            ("pos", "main", "pos_shift", "overview"),
            ("pos", "main", "pms_record", "details"),
            ("pos", "main", "pms_record", ""),
            ("pos", "main", "", "overview"),
            ("pos", "", "pms_record", "overview"),
            ("pos", "", "pos_sale", "overview"),
            ("pms", "main", "pms_record", "overview"),
            ("", "main", "pms_record", "overview"),
        ] {
            assert_eq!(
                today_record_target(app, branch, kind, section),
                Err(PosError::NotFound),
                "must be not found: {app:?} {branch:?} {kind:?} {section:?}"
            );
        }
        assert!(can_today_record(&["pos.sell".to_owned()]));
        assert!(can_today_record(&["pos.read".to_owned()]));
        assert!(!can_today_record(&["pos.kitchen".to_owned()]));
        assert!(!can_today_record(&["pms.frontdesk".to_owned()]));
        assert!(!can_today_record(&[]));
    }

    #[test]
    fn http_get_today_record_denies_before_transport() {
        let port = pair_port(PairRec::new(200, "{}", 200, ""));
        for (app, branch, kind, section, id) in [
            ("pos", "main", "pms_record", "overview", "rec-1"),
            ("pos", "main", "pms_entry", "overview", "rec-1"),
            ("pos", "main", "pms_hotel_record", "overview", "rec-1"),
            ("pos", "main", "pos_sale", "overview", "sale-1"),
            ("pos", "main", "pms_record", "details", "rec-1"),
            ("pos", "main", "pms_record", "", "rec-1"),
            ("pos", "", "pms_record", "overview", "rec-1"),
            ("pos", "main", "pms_record", "overview", ""),
            ("pms", "main", "pms_record", "overview", "rec-1"),
        ] {
            assert_eq!(
                run(port.get_today_record(app, branch, kind, section, id)),
                Err(PosError::NotFound),
                "must be not found without fetch: {app:?} {branch:?} {kind:?} {section:?} {id:?}"
            );
        }
        assert!(
            port.transport.gets().is_empty(),
            "rejected route must not reach transport"
        );
        assert!(
            port.transport.posts().is_empty(),
            "rejected route must not reach transport"
        );
    }

    #[test]
    fn holdings_record_target_denies_pos_context_without_kinds() {
        for (app, holding, kind, section) in [
            ("pos", "acme", "pms_record", "overview"),
            ("pos", "acme", "pms_entry", "overview"),
            ("pos", "acme", "pos_sale", "overview"),
            ("pos", "acme", "pos_shift", "overview"),
            ("pos", "acme", "pos_report", "overview"),
            ("pos", "acme", "pos_report", "details"),
            ("pos", "acme", "pms_record", "details"),
            ("pos", "acme", "pms_record", ""),
            ("pos", "acme", "", "overview"),
            ("pos", "", "pos_sale", "overview"),
            ("pos", "Acme", "pos_sale", "overview"),
            ("pos", "acme/pos", "pos_sale", "overview"),
            ("pos", "acme pos", "pos_sale", "overview"),
            ("pos", "-acme", "pos_sale", "overview"),
            ("pms", "acme", "pms_record", "overview"),
            ("", "acme", "pos_sale", "overview"),
        ] {
            assert_eq!(
                holdings_record_target(app, holding, kind, section),
                Err(PosError::NotFound),
                "must be not found: {app:?} {holding:?} {kind:?} {section:?}"
            );
        }
        assert!(can_holdings_record(&["pos.sell".to_owned()]));
        assert!(can_holdings_record(&["pos.read".to_owned()]));
        assert!(!can_holdings_record(&["pos.kitchen".to_owned()]));
        assert!(!can_holdings_record(&["pms.cashier".to_owned()]));
        assert!(!can_holdings_record(&[]));
    }

    #[test]
    fn http_get_holdings_record_denies_before_transport() {
        let port = pair_port(PairRec::new(200, "{}", 200, ""));
        for (app, holding, kind, section, id) in [
            ("pos", "acme", "pms_record", "overview", "rec-1"),
            ("pos", "acme", "pms_entry", "overview", "rec-1"),
            ("pos", "acme", "pos_sale", "overview", "sale-1"),
            ("pos", "acme", "pos_report", "overview", "dc-1"),
            ("pos", "acme", "pms_record", "details", "rec-1"),
            ("pos", "acme", "pms_record", "", "rec-1"),
            ("pos", "", "pos_sale", "overview", "sale-1"),
            ("pos", "Acme", "pos_sale", "overview", "sale-1"),
            ("pos", "acme", "pos_sale", "overview", ""),
            ("pms", "acme", "pms_record", "overview", "rec-1"),
        ] {
            assert_eq!(
                run(port.get_holdings_record(app, holding, kind, section, id)),
                Err(PosError::NotFound),
                "must be not found without fetch: {app:?} {holding:?} {kind:?} {section:?} {id:?}"
            );
        }
        assert!(
            port.transport.gets().is_empty(),
            "rejected route must not reach transport"
        );
        assert!(
            port.transport.posts().is_empty(),
            "rejected route must not reach transport"
        );
    }

    #[test]
    fn holding_reservations_record_target_denies_pos_context_without_kinds() {
        for (app, holding, kind, section) in [
            ("pos", "acme", "pms_record", "overview"),
            ("pos", "acme", "pms_entry", "overview"),
            ("pos", "acme", "pms_hotel_sources", "overview"),
            ("pos", "acme", "pms_hotel_record", "overview"),
            ("pos", "acme", "pos_sale", "overview"),
            ("pos", "acme", "pms_record", "details"),
            ("pos", "acme", "pms_record", ""),
            ("pos", "acme", "", "overview"),
            ("pos", "", "pms_record", "overview"),
            ("pos", "Acme", "pms_record", "overview"),
            ("pos", "acme/pos", "pms_record", "overview"),
            ("pms", "acme", "pms_record", "overview"),
            ("", "acme", "pms_record", "overview"),
        ] {
            assert_eq!(
                holding_reservations_record_target(app, holding, kind, section),
                Err(PosError::NotFound),
                "must be not found: {app:?} {holding:?} {kind:?} {section:?}"
            );
        }
    }

    #[test]
    fn http_get_holding_reservations_record_denies_before_transport() {
        let port = pair_port(PairRec::new(200, "{}", 200, ""));
        for (app, holding, kind, section, id) in [
            ("pos", "acme", "pms_record", "overview", "rec-1"),
            ("pos", "acme", "pms_entry", "overview", "rec-1"),
            ("pos", "acme", "pos_sale", "overview", "sale-1"),
            ("pos", "acme", "pms_record", "details", "rec-1"),
            ("pos", "acme", "pms_record", "", "rec-1"),
            ("pos", "", "pms_record", "overview", "rec-1"),
            ("pos", "acme", "pms_record", "overview", ""),
            ("pms", "acme", "pms_record", "overview", "rec-1"),
        ] {
            assert_eq!(
                run(port.get_holding_reservations_record(app, holding, kind, section, id)),
                Err(PosError::NotFound),
                "must be not found without fetch: {app:?} {holding:?} {kind:?} {section:?} {id:?}"
            );
        }
        assert!(
            port.transport.gets().is_empty(),
            "rejected route must not reach transport"
        );
        assert!(
            port.transport.posts().is_empty(),
            "rejected route must not reach transport"
        );
    }

    #[test]
    fn holding_night_audit_record_target_denies_pos_context_without_kinds() {
        for (app, holding, kind, section) in [
            ("pos", "acme", "pms_record", "overview"),
            ("pos", "acme", "pms_entry", "overview"),
            ("pos", "acme", "pms_hotel_sources", "overview"),
            ("pos", "acme", "pms_hotel_record", "overview"),
            ("pos", "acme", "pos_sale", "overview"),
            ("pos", "acme", "pms_record", "details"),
            ("pos", "acme", "pms_record", ""),
            ("pos", "acme", "", "overview"),
            ("pos", "", "pms_record", "overview"),
            ("pos", "Acme", "pms_record", "overview"),
            ("pos", "acme/pos", "pms_record", "overview"),
            ("pms", "acme", "pms_record", "overview"),
            ("", "acme", "pms_record", "overview"),
        ] {
            assert_eq!(
                holding_night_audit_record_target(app, holding, kind, section),
                Err(PosError::NotFound),
                "must be not found: {app:?} {holding:?} {kind:?} {section:?}"
            );
        }
    }

    #[test]
    fn http_get_holding_night_audit_record_denies_before_transport() {
        let port = pair_port(PairRec::new(200, "{}", 200, ""));
        for (app, holding, kind, section, id) in [
            ("pos", "acme", "pms_record", "overview", "rec-1"),
            ("pos", "acme", "pms_entry", "overview", "rec-1"),
            ("pos", "acme", "pos_sale", "overview", "sale-1"),
            ("pos", "acme", "pms_record", "details", "rec-1"),
            ("pos", "acme", "pms_record", "", "rec-1"),
            ("pos", "", "pms_record", "overview", "rec-1"),
            ("pos", "acme", "pms_record", "overview", ""),
            ("pms", "acme", "pms_record", "overview", "rec-1"),
        ] {
            assert_eq!(
                run(port.get_holding_night_audit_record(app, holding, kind, section, id)),
                Err(PosError::NotFound),
                "must be not found without fetch: {app:?} {holding:?} {kind:?} {section:?} {id:?}"
            );
        }
        assert!(
            port.transport.gets().is_empty(),
            "rejected route must not reach transport"
        );
        assert!(
            port.transport.posts().is_empty(),
            "rejected route must not reach transport"
        );
    }

    #[test]
    fn holding_today_record_target_denies_pos_context_without_kinds() {
        for (app, holding, kind, section) in [
            ("pos", "acme", "pms_record", "overview"),
            ("pos", "acme", "pms_entry", "overview"),
            ("pos", "acme", "pms_hotel_sources", "overview"),
            ("pos", "acme", "pms_hotel_record", "overview"),
            ("pos", "acme", "pos_sale", "overview"),
            ("pos", "acme", "pms_record", "details"),
            ("pos", "acme", "pms_record", ""),
            ("pos", "acme", "", "overview"),
            ("pos", "", "pms_record", "overview"),
            ("pos", "Acme", "pms_record", "overview"),
            ("pos", "acme/pos", "pms_record", "overview"),
            ("pms", "acme", "pms_record", "overview"),
            ("", "acme", "pms_record", "overview"),
        ] {
            assert_eq!(
                holding_today_record_target(app, holding, kind, section),
                Err(PosError::NotFound),
                "must be not found: {app:?} {holding:?} {kind:?} {section:?}"
            );
        }
    }

    #[test]
    fn http_get_holding_today_record_denies_before_transport() {
        let port = pair_port(PairRec::new(200, "{}", 200, ""));
        for (app, holding, kind, section, id) in [
            ("pos", "acme", "pms_record", "overview", "rec-1"),
            ("pos", "acme", "pms_entry", "overview", "rec-1"),
            ("pos", "acme", "pos_sale", "overview", "sale-1"),
            ("pos", "acme", "pms_record", "details", "rec-1"),
            ("pos", "acme", "pms_record", "", "rec-1"),
            ("pos", "", "pms_record", "overview", "rec-1"),
            ("pos", "acme", "pms_record", "overview", ""),
            ("pms", "acme", "pms_record", "overview", "rec-1"),
        ] {
            assert_eq!(
                run(port.get_holding_today_record(app, holding, kind, section, id)),
                Err(PosError::NotFound),
                "must be not found without fetch: {app:?} {holding:?} {kind:?} {section:?} {id:?}"
            );
        }
        assert!(
            port.transport.gets().is_empty(),
            "rejected route must not reach transport"
        );
        assert!(
            port.transport.posts().is_empty(),
            "rejected route must not reach transport"
        );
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
    fn http_split_sale_line_wire_and_receipt() {
        let reply = r#"{"data":{"id":"22222222-2222-2222-2222-222222222222"}}"#;
        let port = seat_port("", reply);
        assert_eq!(
            run(port.split_sale_line("sale-1", 3, "line-1", 1000)),
            Ok("22222222-2222-2222-2222-222222222222".to_owned())
        );
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/sale.split "));
        let body: serde_json::Value = serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
            .expect("json body");
        assert_eq!(
            body,
            json!({"id": "sale-1", "expectedVersion": 3, "lineId": "line-1", "quantityMilli": 1000})
        );
        assert!(posts[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && !value.is_empty()));
        let refused = seat_port("", reply);
        assert!(matches!(
            run(refused.split_sale_line("sale-1", 3, "line-1", 0)),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.posts().is_empty());
        let same_id = seat_port("", r#"{"data":{"id":"sale-1"}}"#);
        assert!(matches!(
            run(same_id.split_sale_line("sale-1", 3, "line-1", 1000)),
            Err(PosError::Unavailable(_))
        ));
        let versioned = seat_port(
            "",
            r#"{"data":{"id":"22222222-2222-2222-2222-222222222222","version":1}}"#,
        );
        assert!(matches!(
            run(versioned.split_sale_line("sale-1", 3, "line-1", 1000)),
            Err(PosError::Unavailable(_))
        ));
    }

    #[test]
    fn http_merge_sale_wire_and_receipt() {
        let port = seat_port("", r#"{"data":{"id":"sale-1","version":4}}"#);
        assert_eq!(run(port.merge_sale("sale-1", 3, "sale-2", 7)), Ok(()));
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/sale.merge "));
        let body: serde_json::Value = serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
            .expect("json body");
        assert_eq!(
            body,
            json!({"id": "sale-1", "expectedVersion": 3, "targetId": "sale-2", "targetVersion": 7})
        );
        assert!(posts[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && !value.is_empty()));
        let refused = seat_port("", r#"{"data":{"id":"sale-1","version":4}}"#);
        assert!(matches!(
            run(refused.merge_sale("sale-1", 3, "sale-1", 7)),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.merge_sale("sale-1", 3, "sale-2", 0)),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.posts().is_empty());
        let mismatched = seat_port("", r#"{"data":{"id":"sale-1","version":99}}"#);
        assert!(matches!(
            run(mismatched.merge_sale("sale-1", 3, "sale-2", 7)),
            Err(PosError::Unavailable(_))
        ));
    }

    #[test]
    fn http_set_sale_customer_wire_and_receipt() {
        let port = seat_port("", r#"{"data":{"id":"sale-1","version":4}}"#);
        assert_eq!(
            run(port.set_sale_customer("sale-1", 3, Some(" party-9 "))),
            Ok(())
        );
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/sale.customer "));
        let body: serde_json::Value = serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
            .expect("json body");
        assert_eq!(
            body,
            json!({"id": "sale-1", "expectedVersion": 3, "partyId": "party-9"})
        );
        let clearing = seat_port("", r#"{"data":{"id":"sale-1","version":4}}"#);
        assert_eq!(run(clearing.set_sale_customer("sale-1", 3, None)), Ok(()));
        let clear_posts = clearing.transport.posts();
        let clear_body: serde_json::Value =
            serde_json::from_str(&clear_posts[0].1[clear_posts[0].1.find('{').expect("body")..])
                .expect("json body");
        assert_eq!(clear_body, json!({"id": "sale-1", "expectedVersion": 3}));
        let refused = seat_port("", r#"{"data":{"id":"sale-1","version":4}}"#);
        assert!(matches!(
            run(refused.set_sale_customer("sale-1", 3, Some("   "))),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.set_sale_customer("sale-1", 3, Some(&"a".repeat(129)))),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.posts().is_empty());
    }

    #[test]
    fn http_search_customers_wire_and_parse() {
        let body = r#"{"data":[{"id":"party-1","name":"Nida","phone":"081-111","notification_email":"nida@example.test","address_json":"{}","version":2},{"id":"party-2","name":"Acme","phone":null,"notification_email":null,"address_json":"{}","version":1}]}"#;
        let port = seat_port(body, "{}");
        let hits = run(port.search_customers(" nida ")).expect("customer hits parse");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].id, "party-1");
        assert_eq!(hits[0].name, "Nida");
        assert_eq!(hits[0].phone.as_deref(), Some("081-111"));
        assert_eq!(hits[0].email.as_deref(), Some("nida@example.test"));
        assert_eq!(hits[0].version, 2);
        assert_eq!(hits[1].phone, None);
        assert_eq!(hits[1].email, None);
        let calls = port.transport.calls.lock().expect("calls lock").clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://pos.test/api/v1/holdings/acme/pos/customers/search?q=nida"
        );
    }

    #[test]
    fn http_search_customers_empty_query_and_encoding() {
        let port = seat_port(r#"{"data":[]}"#, "{}");
        assert_eq!(run(port.search_customers("  ")), Ok(Vec::new()));
        let calls = port.transport.calls.lock().expect("calls lock").clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://pos.test/api/v1/holdings/acme/pos/customers/search"
        );
        let port = seat_port(r#"{"data":[]}"#, "{}");
        assert_eq!(run(port.search_customers("Somchai café")), Ok(Vec::new()));
        let calls = port.transport.calls.lock().expect("calls lock").clone();
        assert_eq!(
            calls[0].1,
            "http://pos.test/api/v1/holdings/acme/pos/customers/search?q=Somchai%20caf%C3%A9"
        );
    }

    #[test]
    fn http_search_customers_validation_stays_local() {
        let refused = seat_port(r#"{"data":[]}"#, "{}");
        assert!(matches!(
            run(refused.search_customers(&"a".repeat(101))),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.calls.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn http_search_customers_malformed_fails_closed() {
        let cases = [
            "{}",
            r#"{"data":{}}"#,
            r#"{"data":[{"id":"party-1","name":"Nida","phone":null,"notification_email":null,"address_json":"{}"}]}"#,
            r#"{"data":[{"id":"party-1","name":"Nida","phone":null,"notification_email":null,"address_json":"{}","version":0}]}"#,
            r#"{"data":[{"id":"","name":"Nida","phone":null,"notification_email":null,"address_json":"{}","version":1}]}"#,
            r#"{"data":[{"id":"party 1","name":"Nida","phone":null,"notification_email":null,"address_json":"{}","version":1}]}"#,
            r#"{"data":[{"id":"party-1","name":"","phone":null,"notification_email":null,"address_json":"{}","version":1}]}"#,
            r#"{"data":[{"id":"party-1","name":"Nida","phone":81,"notification_email":null,"address_json":"{}","version":1}]}"#,
            r#"{"data":[{"id":"party-1","name":"Nida","phone":null,"notification_email":null,"version":1}]}"#,
        ];
        for body in cases {
            let port = seat_port(body, "{}");
            assert!(
                matches!(run(port.search_customers("nida")), Err(PosError::Unavailable(_))),
                "malformed customer search must fail closed: {body}"
            );
        }
        let row = r#"{"id":"party-1","name":"Nida","phone":null,"notification_email":null,"address_json":"{}","version":1}"#;
        let many = format!("{{\"data\":[{}]}}", vec![row; 101].join(","));
        let port = seat_port(&many, "{}");
        assert!(matches!(
            run(port.search_customers("nida")),
            Err(PosError::Unavailable(_))
        ));
    }

    #[test]
    fn bare_port_customer_search_defaults_fail_closed() {
        let port = BarePort;
        assert!(matches!(
            run(port.search_customers("nida")),
            Err(PosError::Unavailable(_))
        ));
    }

    fn customer_create_input() -> CustomerCreate {
        CustomerCreate {
            name: " Nida ".to_owned(),
            phone: " 081-111 ".to_owned(),
            email: "nida@example.test".to_owned(),
            address: Some(CustomerAddress {
                line1: " 12/1 Rd ".to_owned(),
                city: " Bangkok ".to_owned(),
                postal_code: " 10200 ".to_owned(),
            }),
        }
    }

    #[test]
    fn http_create_customer_wire_and_receipt() {
        let reply = r#"{"data":{"id":"party-9","name":"Nida"}}"#;
        let port = seat_port("", reply);
        assert_eq!(
            run(port.create_customer(&customer_create_input())),
            Ok("party-9".to_owned())
        );
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/customer.create "));
        let body: serde_json::Value = serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
            .expect("json body");
        assert_eq!(
            body,
            json!({
                "name": "Nida",
                "phone": "081-111",
                "email": "nida@example.test",
                "address": {"line1": "12/1 Rd", "city": "Bangkok", "postalCode": "10200", "countryCode": "TH"}
            })
        );
        let key = posts[0]
            .2
            .iter()
            .find(|(name, _)| name == "idempotency-key")
            .map(|(_, value)| value.clone())
            .expect("idempotency key");
        let replay = seat_port("", reply);
        assert_eq!(
            run(replay.create_customer(&customer_create_input())),
            Ok("party-9".to_owned())
        );
        let replay_key = replay.transport.posts()[0]
            .2
            .iter()
            .find(|(name, _)| name == "idempotency-key")
            .map(|(_, value)| value.clone())
            .expect("idempotency key");
        assert_eq!(key, replay_key);
        let mut corrected = customer_create_input();
        corrected.phone = "082-222".to_owned();
        let changed = seat_port("", reply);
        assert_eq!(
            run(changed.create_customer(&corrected)),
            Ok("party-9".to_owned())
        );
        let changed_key = changed.transport.posts()[0]
            .2
            .iter()
            .find(|(name, _)| name == "idempotency-key")
            .map(|(_, value)| value.clone())
            .expect("idempotency key");
        assert_ne!(key, changed_key);
        let bare = seat_port("", r#"{"data":{"id":"party-9","name":"Nida"}}"#);
        assert_eq!(
            run(bare.create_customer(&CustomerCreate {
                name: "Nida".to_owned(),
                phone: String::new(),
                email: String::new(),
                address: None,
            })),
            Ok("party-9".to_owned())
        );
        let bare_body: serde_json::Value =
            serde_json::from_str(&bare.transport.posts()[0].1[bare.transport.posts()[0].1.find('{').expect("body")..])
                .expect("json body");
        assert_eq!(
            bare_body,
            json!({"name": "Nida", "phone": "", "email": "", "address": null})
        );
    }

    #[test]
    fn http_create_customer_validation_stays_local() {
        let reply = r#"{"data":{"id":"party-9","name":"Nida"}}"#;
        let port = seat_port("", reply);
        let mut cases = Vec::new();
        let mut input = customer_create_input();
        input.name = "   ".to_owned();
        cases.push(input);
        let mut input = customer_create_input();
        input.name = "a".repeat(201);
        cases.push(input);
        let mut input = customer_create_input();
        input.phone = "a".repeat(51);
        cases.push(input);
        let mut input = customer_create_input();
        input.email = "nida@example".to_owned();
        cases.push(input);
        let mut input = customer_create_input();
        input.email = " nida@example.test ".to_owned();
        cases.push(input);
        let mut input = customer_create_input();
        input.address = Some(CustomerAddress {
            line1: "a".repeat(201),
            city: "Bangkok".to_owned(),
            postal_code: "10200".to_owned(),
        });
        cases.push(input);
        let mut input = customer_create_input();
        input.address = Some(CustomerAddress {
            line1: "12/1 Rd".to_owned(),
            city: "a".repeat(101),
            postal_code: "10200".to_owned(),
        });
        cases.push(input);
        let mut input = customer_create_input();
        input.address = Some(CustomerAddress {
            line1: "12/1 Rd".to_owned(),
            city: "Bangkok".to_owned(),
            postal_code: "a".repeat(31),
        });
        cases.push(input);
        for input in &cases {
            assert!(matches!(
                run(port.create_customer(input)),
                Err(PosError::Invalid(_))
            ));
        }
        assert!(port.transport.posts().is_empty());
    }

    #[test]
    fn http_create_customer_malformed_receipt_fails_closed() {
        let cases = [
            "{}",
            r#"{"data":{}}"#,
            r#"{"data":{"id":"","name":"Nida"}}"#,
            r#"{"data":{"id":"party-9"}}"#,
            r#"{"data":{"id":"party-9","name":"Other"}}"#,
            r#"{"data":{"id":"party-9","name":" Nida "}}"#,
            r#"{"data":{"id":9,"name":"Nida"}}"#,
        ];
        for body in cases {
            let port = seat_port("", body);
            assert!(
                matches!(
                    run(port.create_customer(&customer_create_input())),
                    Err(PosError::Unavailable(_))
                ),
                "malformed customer receipt must fail closed: {body}"
            );
            assert_eq!(port.transport.posts().len(), 1);
        }
    }

    #[test]
    fn http_create_customer_duplicate_surfaces_as_error() {
        let port = pair_port(PairRec::new(
            200,
            "",
            422,
            r#"{"error":{"code":"POS_CUSTOMER_DUPLICATE","message":"duplicate customer"}}"#,
        ));
        assert_eq!(
            run(port.create_customer(&customer_create_input())),
            Err(PosError::Invalid("duplicate customer".to_owned()))
        );
        assert_eq!(port.transport.posts().len(), 1);
    }

    #[test]
    fn bare_port_customer_create_defaults_fail_closed() {
        let port = BarePort;
        assert!(matches!(
            run(port.create_customer(&customer_create_input())),
            Err(PosError::Unavailable(_))
        ));
    }

    fn push_port(get_body: &str) -> HttpPosPort<SeatRec> {
        let context =
            erpx_client::Context::new("company-1", "assign-1", 1, 1, None, None).expect("context");
        HttpPosPort::new(
            "http://pos.test",
            "acme",
            vec![(
                "x-erpx-context-session".to_owned(),
                "session-1".to_owned(),
            )],
            SeatRec::new(get_body, "{}"),
        )
        .with_context(context)
        .with_context_user("user-1")
    }

    #[test]
    fn http_push_settings_wire_and_parse() {
        let body = r#"{"data":{"available":true,"publicKey":"BPublicKey","preferences":{"enabled":true,"work_enabled":true,"mention_enabled":false,"system_enabled":true,"calendar_enabled":false,"notice_enabled":true,"quiet_start_minute":1320,"quiet_end_minute":420},"deviceCount":1}}"#;
        let port = push_port(body);
        let settings = run(port.get_push_settings()).expect("push settings parse");
        assert!(settings.available);
        assert_eq!(settings.public_key.as_deref(), Some("BPublicKey"));
        assert_eq!(settings.device_count, 1);
        let prefs = settings.preferences.clone().expect("preferences");
        assert!(prefs.enabled);
        assert!(prefs.work_enabled);
        assert!(!prefs.mention_enabled);
        assert!(!prefs.calendar_enabled);
        assert_eq!(prefs.quiet_start_minute, Some(1320));
        assert_eq!(prefs.quiet_end_minute, Some(420));
        let calls = port.transport.calls.lock().expect("calls lock").clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(calls[0].1, "http://pos.test/api/v1/holdings/acme/push");
        assert_eq!(
            head(&calls[0].2, "x-erpx-context-company"),
            Some("company-1")
        );
        assert_eq!(head(&calls[0].2, "x-erpx-context-user"), Some("user-1"));
        assert_eq!(
            head(&calls[0].2, "x-erpx-context-session"),
            Some("session-1")
        );
        let port = push_port(
            r#"{"data":{"available":false,"publicKey":null,"preferences":null,"deviceCount":0}}"#,
        );
        let settings = run(port.get_push_settings()).expect("unavailable push settings parse");
        assert!(!settings.available);
        assert_eq!(settings.public_key, None);
        assert_eq!(settings.preferences, None);
        assert_eq!(settings.device_count, 0);
    }

    #[test]
    fn http_push_settings_malformed_fails_closed() {
        let cases = [
            "{}",
            r#"{"data":{}}"#,
            r#"{"data":{"available":true,"publicKey":"BKey","preferences":null,"deviceCount":-1}}"#,
            r#"{"data":{"available":false,"publicKey":null,"preferences":null,"deviceCount":1}}"#,
            r#"{"data":{"available":false,"publicKey":"BKey","preferences":null,"deviceCount":0}}"#,
            r#"{"data":{"available":true,"publicKey":"BKey","preferences":{"enabled":true},"deviceCount":0}}"#,
            r#"{"data":{"available":true,"publicKey":"BKey","preferences":{"enabled":true,"work_enabled":true,"mention_enabled":true,"system_enabled":true,"calendar_enabled":true,"notice_enabled":true,"quiet_start_minute":60,"quiet_end_minute":60},"deviceCount":0}}"#,
            r#"{"data":{"available":true,"publicKey":"BKey","preferences":{"enabled":true,"work_enabled":true,"mention_enabled":true,"system_enabled":true,"calendar_enabled":true,"notice_enabled":true,"quiet_start_minute":1440,"quiet_end_minute":60},"deviceCount":0}}"#,
            r#"{"data":{"available":true,"publicKey":"BKey","preferences":{"enabled":true,"work_enabled":true,"mention_enabled":true,"system_enabled":true,"calendar_enabled":true,"notice_enabled":true,"quiet_start_minute":60,"quiet_end_minute":null},"deviceCount":0}}"#,
            r#"{"data":{"available":true,"publicKey":"","preferences":null,"deviceCount":0}}"#,
        ];
        for body in cases {
            let port = push_port(body);
            assert!(
                matches!(run(port.get_push_settings()), Err(PosError::Unavailable(_))),
                "malformed push settings must fail closed: {body}"
            );
        }
    }

    #[test]
    fn http_push_settings_requires_scoped_context() {
        let body = r#"{"data":{"available":false,"publicKey":null,"preferences":null,"deviceCount":0}}"#;
        let port = seat_port(body, "{}");
        assert!(matches!(
            run(port.get_push_settings()),
            Err(PosError::Invalid(_))
        ));
        assert!(port.transport.calls.lock().expect("calls lock").is_empty());
        let context =
            erpx_client::Context::new("company-1", "assign-1", 1, 1, None, None).expect("context");
        let port = HttpPosPort::new("http://pos.test", "acme", Vec::new(), SeatRec::new(body, "{}"))
            .with_context(context)
            .with_context_user("user-1");
        assert!(matches!(
            run(port.get_push_settings()),
            Err(PosError::Invalid(_))
        ));
        assert!(port.transport.calls.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn bare_port_push_settings_defaults_fail_closed() {
        let port = BarePort;
        assert!(matches!(
            run(port.get_push_settings()),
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
    fn http_record_payment_validates_and_posts() {
        let refused = seat_port("", "{}");
        assert!(matches!(
            run(refused.record_payment("sale-1", 3, "transfer", 10000, " x ", "")),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.record_payment("sale-1", 3, "stripe_promptpay", 10000, "", "payer")),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.record_payment("sale-1", 3, "cash", 10000, "", "")),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.posts().is_empty());
        let port = seat_port("", r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","saleId":"sale-1","version":4}}"#);
        assert_eq!(
            run(port.record_payment("sale-1", 3, "transfer", 10000, "REF-1", "")),
            Ok(())
        );
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/payment.create "));
        let body: serde_json::Value = serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
            .expect("json body");
        assert_eq!(body["method"], "transfer");
        assert_eq!(body["amountMinor"], 10000);
        assert_eq!(body["tenderedMinor"], 10000);
        assert_eq!(body["reference"], "REF-1");
        assert_eq!(body["expectedVersion"], 3);
        assert!(posts[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && !value.is_empty()));
    }

    #[test]
    fn http_retry_and_cancel_payment_wire_and_receipt() {
        let refused = seat_port("", "{}");
        assert!(matches!(
            run(refused.retry_payment("pay-1", 2, Some("payer"))),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.retry_payment("pay-1", 0, None)),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.cancel_payment("", 2)),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.posts().is_empty());
        let port = seat_port(
            "",
            r#"{"data":{"id":"pay-1","version":3,"queued":true,"operation":"payment.retry"}}"#,
        );
        assert_eq!(run(port.retry_payment("pay-1", 2, None)), Ok(()));
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/payment.retry "));
        let body: serde_json::Value = serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
            .expect("json body");
        assert_eq!(body["id"], "pay-1");
        assert_eq!(body["expectedVersion"], 2);
        assert!(body.get("payerEmail").is_none());
        let emailed = seat_port(
            "",
            r#"{"data":{"id":"pay-1","version":3,"queued":true,"operation":"payment.retry"}}"#,
        );
        assert_eq!(
            run(emailed.retry_payment("pay-1", 2, Some(" nida@example.test "))),
            Ok(())
        );
        let posts = emailed.transport.posts();
        let body: serde_json::Value = serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
            .expect("json body");
        assert_eq!(body["payerEmail"], "nida@example.test");
        let cancelling = seat_port(
            "",
            r#"{"data":{"id":"pay-1","version":3,"queued":true,"operation":"payment.cancel"}}"#,
        );
        assert_eq!(run(cancelling.cancel_payment("pay-1", 2)), Ok(()));
        let posts = cancelling.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/payment.cancel "));
        let body: serde_json::Value = serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
            .expect("json body");
        assert_eq!(body["id"], "pay-1");
        assert_eq!(body["expectedVersion"], 2);
        assert!(body.get("payerEmail").is_none());
        let mismatched = seat_port(
            "",
            r#"{"data":{"id":"pay-9","version":3,"queued":true,"operation":"payment.cancel"}}"#,
        );
        assert!(matches!(
            run(mismatched.cancel_payment("pay-1", 2)),
            Err(PosError::Unavailable(_))
        ));
        assert_eq!(mismatched.transport.posts().len(), 1);
        for body in [
            r#"{"data":{"id":"pay-1","version":3,"operation":"payment.cancel"}}"#,
            r#"{"data":{"id":"pay-1","version":3,"queued":false,"operation":"payment.cancel"}}"#,
            r#"{"data":{"id":"pay-1","version":3,"queued":"true","operation":"payment.cancel"}}"#,
            r#"{"data":{"id":"pay-1","queued":true,"operation":"payment.cancel"}}"#,
            r#"{"data":{"id":"pay-1","version":2,"queued":true,"operation":"payment.cancel"}}"#,
            r#"{"data":{"id":"pay-1","version":4,"queued":true,"operation":"payment.cancel"}}"#,
            r#"{"data":{"id":"pay-1","version":3.0,"queued":true,"operation":"payment.cancel"}}"#,
            r#"{"data":{"id":"pay-1","version":"3","queued":true,"operation":"payment.cancel"}}"#,
            r#"{"data":{"id":"pay-1","version":3,"queued":true}}"#,
            r#"{"data":{"id":"pay-1","version":3,"queued":true,"operation":"payment.retry"}}"#,
            r#"{"data":{"id":"pay-1","version":3,"queued":true,"operation":"payment.cancel","paid":true}}"#,
            r#"{"data":{"version":3,"queued":true,"operation":"payment.cancel"}}"#,
            r#"{"data":{"id":7,"version":3,"queued":true,"operation":"payment.cancel"}}"#,
            r#"{"data":{"id":"pay-1"}}"#,
        ] {
            let refused = seat_port("", body);
            assert!(
                matches!(
                    run(refused.cancel_payment("pay-1", 2)),
                    Err(PosError::Unavailable(_))
                ),
                "strict cancel receipt must fail: {body}"
            );
            assert_eq!(refused.transport.posts().len(), 1);
        }
        let refused_retry = seat_port(
            "",
            r#"{"data":{"id":"pay-1","version":3,"queued":true,"operation":"payment.cancel"}}"#,
        );
        assert!(matches!(
            run(refused_retry.retry_payment("pay-1", 2, None)),
            Err(PosError::Unavailable(_))
        ));
        assert_eq!(refused_retry.transport.posts().len(), 1);
        let overflow = seat_port(
            "",
            r#"{"data":{"id":"pay-1","version":3,"queued":true,"operation":"payment.cancel"}}"#,
        );
        assert!(matches!(
            run(overflow.cancel_payment("pay-1", i64::MAX)),
            Err(PosError::Unavailable(_))
        ));
        assert_eq!(overflow.transport.posts().len(), 1);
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
        let wrong_scope = r#"{"data":{"companyId":"company-9","userId":"user-1","registers":[],"tables":[{"id":"t-1","name":"T01","register_id":"reg-1","seats":4}],"sales":[]},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let refused = pair_port(PairRec::new(200, wrong_scope, 200, ""));
        assert_eq!(
            run(refused.list_tables()),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let matching_scope = wrong_scope.replace("company-9", "company-1");
        let port = pair_port(PairRec::new(200, &matching_scope, 200, ""));
        let tables = run(port.list_tables()).expect("matching scope tables");
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].id, "t-1");
        let unscoped = r#"{"data":{"userId":"user-1","registers":[],"tables":[{"id":"t-1","name":"T01","register_id":"reg-1","seats":4}],"sales":[]},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, unscoped, 200, ""));
        assert_eq!(
            run(port.list_tables()),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let no_context = matching_scope.replace(
            r#""context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}"#,
            r#""context":{"branchSlug":"main"}"#,
        );
        let port = pair_port(PairRec::new(200, &no_context, 200, ""));
        assert_eq!(
            run(port.list_tables()),
            Err(PosError::Unavailable("workspace context mismatch".to_owned()))
        );
    }

    #[test]
    fn http_startup_parses_views_and_rejects_company_mismatch() {
        let key = "a".repeat(64);
        let body = format!(
            r#"{{"data":{{"prerequisites":{{"companyId":"co-1","available":true,"configured":false,"contextKey":"{key}","canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":false,"canConfirmRate":false,"unsupportedExistingMapping":false,"unavailableReason":null,"charts":[{{"id":"chart-1","name":"Main","baseCurrency":"THB"}}],"accounts":[{{"id":"acc-1","chartId":"chart-1","code":"1000","name":"Cash","category":"asset","currency":"THB","controlKind":"bank"}}],"periods":[],"rates":[]}},"mapping":{{"companyId":"co-1","available":true,"configured":false,"version":0,"canConfigure":true,"contextKey":"{key}","configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unsupportedExistingMapping":false,"unavailableReason":null}},"workspace":{{"companyId":"co-1","available":true,"contextKey":"{key}","configured":false,"settingsVersion":null,"documentCurrency":"THB","canCreateWarehouse":true,"canCreateProduct":true,"canPrepareInitialStock":false,"canBootstrap":false,"canConfigureCatalogue":false,"canApproveAccounting":false,"accountingPrepared":false,"accountingApproved":false,"unavailableReason":null,"bankAccounts":[],"branches":[{{"id":"br-1","name":"HQ"}}],"warehouses":[],"products":[],"registers":[{{"id":"reg-1","name":"Front","mode":"retail","active":true}}]}}}}}}"#
        );
        let port = seat_port(&body, "{}");
        let page = run(port.get_startup()).expect("startup parses");
        assert_eq!(page.prerequisites.charts.len(), 1);
        assert_eq!(page.prerequisites.accounts[0].code, "1000");
        assert_eq!(page.mapping.context_key.as_deref(), Some(key.as_str()));
        assert_eq!(page.workspace.branches[0].1, "HQ");
        assert_eq!(
            page.workspace.registers,
            vec![(
                "reg-1".to_owned(),
                "Front".to_owned(),
                true,
                "retail".to_owned()
            )]
        );
        let wrong = body.replace("\"companyId\":\"co-1\",\"available\":true,\"contextKey\"", "\"companyId\":\"co-9\",\"available\":true,\"contextKey\"");
        let refused = seat_port(&wrong, "{}");
        assert!(matches!(run(refused.get_startup()), Err(PosError::Unavailable(_))));
        let no_mode = body.replace("\"mode\":\"retail\",", "");
        let refused_mode = seat_port(&no_mode, "{}");
        assert!(matches!(run(refused_mode.get_startup()), Err(PosError::Unavailable(_))));
        let restaurant = body.replace("\"mode\":\"retail\"", "\"mode\":\"restaurant\"");
        let other = seat_port(&restaurant, "{}");
        let page = run(other.get_startup()).expect("restaurant startup parses");
        assert_eq!(page.workspace.registers[0].3, "restaurant");
        let numeric_mode = body.replace("\"mode\":\"retail\"", "\"mode\":1");
        let refused_numeric = seat_port(&numeric_mode, "{}");
        assert!(matches!(
            run(refused_numeric.get_startup()),
            Err(PosError::Unavailable(_))
        ));
        let wrong_map = body.replace("\"mapping\":{\"companyId\":\"co-1\"", "\"mapping\":{\"companyId\":\"co-9\"");
        let refused_map = seat_port(&wrong_map, "{}");
        assert!(matches!(run(refused_map.get_startup()), Err(PosError::Unavailable(_))));
        let numeric_key = body.replace(&format!("\"contextKey\":\"{key}\""), "\"contextKey\":7");
        let refused_key = seat_port(&numeric_key, "{}");
        assert!(matches!(run(refused_key.get_startup()), Err(PosError::Unavailable(_))));
        let missing_key = body.replace(&format!("\"contextKey\":\"{key}\","), "");
        let refused_missing = seat_port(&missing_key, "{}");
        assert!(matches!(run(refused_missing.get_startup()), Err(PosError::Unavailable(_))));
        let null_key = body.replace(&format!("\"contextKey\":\"{key}\""), "\"contextKey\":null");
        let refused_null = seat_port(&null_key, "{}");
        assert!(matches!(run(refused_null.get_startup()), Err(PosError::Unavailable(_))));
        let short_key = body.replace(&format!("\"contextKey\":\"{key}\""), "\"contextKey\":\"abc\"");
        let refused_short = seat_port(&short_key, "{}");
        assert!(matches!(run(refused_short.get_startup()), Err(PosError::Unavailable(_))));
        let absent = r#"{"data":{"prerequisites":{"companyId":"co-1","available":false,"configured":null,"contextKey":null,"canCreateChart":false,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"unsupportedExistingMapping":false,"unavailableReason":"purchase-required","charts":[],"accounts":[],"periods":[],"rates":[]},"mapping":{"companyId":"co-1","available":false,"configured":null,"version":null,"canConfigure":false,"contextKey":null,"configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unsupportedExistingMapping":false,"unavailableReason":"authority-required"},"workspace":{"companyId":"co-1","available":false,"contextKey":null,"documentCurrency":null,"canCreateWarehouse":false,"canCreateProduct":false,"canPrepareInitialStock":false,"canBootstrap":false,"canConfigureCatalogue":false,"canApproveAccounting":false,"configured":null,"settingsVersion":null,"accountingPrepared":false,"accountingApproved":false,"unavailableReason":"posting-setup-required","bankAccounts":[],"branches":[],"warehouses":[],"products":[],"registers":[]}}}"#;
        let absent_port = seat_port(absent, "{}");
        let view = run(absent_port.get_startup()).expect("absent startup parses");
        assert_eq!(view.prerequisites.context_key, None);
        assert_eq!(view.prerequisites.unavailable_reason, "purchase-required");
        assert_eq!(view.mapping.unavailable_reason, "authority-required");
        assert_eq!(view.workspace.unavailable_reason, "posting-setup-required");
        let promised = absent.replace("\"contextKey\":null", &format!("\"contextKey\":\"{key}\""));
        let refused_promised = seat_port(&promised, "{}");
        assert!(matches!(run(refused_promised.get_startup()), Err(PosError::Unavailable(_))));
    }

    #[test]
    fn http_create_startup_posts_kind_and_binds_receipt() {
        let port = seat_port("", r#"{"data":{"id":"chart-1","version":1}}"#);
        let body = serde_json::json!({"expectedVersion": 0, "contextKey": "a".repeat(64), "input": {"name": "Main", "baseCurrency": "THB", "accountingBasis": "IFRS"}});
        assert_eq!(run(port.create_startup("charts", &body)), Ok("chart-1".to_owned()));
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/startup/charts "));
        let refused = seat_port("", r#"{"data":{}}"#);
        assert!(matches!(run(refused.create_startup("charts", &body)), Err(PosError::Unavailable(_))));
        let bad_kind = seat_port("", "{}");
        assert!(matches!(run(bad_kind.create_startup("nope", &body)), Err(PosError::Invalid(_))));
        assert!(bad_kind.transport.posts().is_empty());
    }

    #[test]
    fn http_bootstrap_settings_posts_operation_and_binds_register_receipt() {
        fn boot_port(body: &str) -> HttpPosPort<SeatRec> {
            seat_port("", body)
                .with_context(
                    erpx_client::Context::new("co-1", "asg-1", 1, 1, None, None)
                        .expect("context"),
                )
                .with_context_user("user-1")
        }
        let receipt = r#"{"data":{"id":"co-1","mode":"retail","registerId":"reg-1","registerName":"Main retail register","warehouseId":"wh-1","bankAccountId":"bank-9","registerReused":false,"accountsCreated":[]}}"#;
        let setup = BootstrapSetup {
            register_id: None,
            warehouse_id: Some("wh-1".to_owned()),
            bank_account_id: Some("bank-9".to_owned()),
            mode: "retail".to_owned(),
            register_name: None,
        };
        let port = boot_port(receipt);
        assert_eq!(run(port.bootstrap_settings(&setup)), Ok("reg-1".to_owned()));
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/settings.bootstrap "));
        assert!(posts[0].1.contains("\"warehouseId\":\"wh-1\""));
        assert!(posts[0].1.contains("\"bankAccountId\":\"bank-9\""));
        assert!(!posts[0].1.contains("\"registerId\""));
        let wrong_mode = boot_port(receipt);
        let restaurant = BootstrapSetup { mode: "restaurant".to_owned(), ..setup.clone() };
        assert!(matches!(run(wrong_mode.bootstrap_settings(&restaurant)), Err(PosError::Unavailable(_))));
        let bad_mode = boot_port("{}");
        let invalid = BootstrapSetup { mode: "kiosk".to_owned(), ..setup.clone() };
        assert!(matches!(run(bad_mode.bootstrap_settings(&invalid)), Err(PosError::Invalid(_))));
        assert!(bad_mode.transport.posts().is_empty());
        let blank_ref = boot_port("{}");
        let blank = BootstrapSetup { warehouse_id: Some(String::new()), ..setup.clone() };
        assert!(matches!(run(blank_ref.bootstrap_settings(&blank)), Err(PosError::Invalid(_))));
        assert!(blank_ref.transport.posts().is_empty());
        let bare = seat_port("", receipt);
        assert!(matches!(run(bare.bootstrap_settings(&setup)), Err(PosError::Invalid(_))));
        assert!(bare.transport.posts().is_empty());
        let no_user = seat_port("", receipt).with_context(
            erpx_client::Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"),
        );
        assert!(matches!(run(no_user.bootstrap_settings(&setup)), Err(PosError::Invalid(_))));
        assert!(no_user.transport.posts().is_empty());
        let bad_user = seat_port("", receipt)
            .with_context(
                erpx_client::Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"),
            )
            .with_context_user("");
        assert!(matches!(run(bad_user.bootstrap_settings(&setup)), Err(PosError::Invalid(_))));
        assert!(bad_user.transport.posts().is_empty());
        let minimal = boot_port(r#"{"data":{"id":"x","registerId":"r"}}"#);
        assert!(matches!(run(minimal.bootstrap_settings(&setup)), Err(PosError::Unavailable(_))));
        assert_eq!(minimal.transport.posts().len(), 1);
        for body in [
            receipt.replace("\"id\":\"co-1\"", "\"id\":\"co-9\""),
            receipt.replace("\"bankAccountId\":\"bank-9\",", ""),
            receipt.replace(",\"accountsCreated\":[]", ""),
            receipt.replace("\"warehouseId\":\"wh-1\"", "\"warehouseId\":\"wh-9\""),
            receipt.replace("\"bankAccountId\":\"bank-9\"", "\"bankAccountId\":\"bank-8\""),
            receipt.replace(
                "\"accountsCreated\":[]",
                "\"accountsCreated\":[{\"id\":\"a-1\",\"code\":\"POS-BANK\"}]",
            ),
        ] {
            let refused = boot_port(&body);
            assert!(matches!(
                run(refused.bootstrap_settings(&setup)),
                Err(PosError::Unavailable(_))
            ));
        }
        let reused = receipt.replace("\"registerReused\":false", "\"registerReused\":true");
        let reuse_setup = BootstrapSetup {
            register_id: Some("reg-1".to_owned()),
            warehouse_id: None,
            ..setup.clone()
        };
        let reused_port = boot_port(&reused);
        assert_eq!(
            run(reused_port.bootstrap_settings(&reuse_setup)),
            Ok("reg-1".to_owned())
        );
        let fresh_port = boot_port(receipt);
        assert!(matches!(
            run(fresh_port.bootstrap_settings(&reuse_setup)),
            Err(PosError::Unavailable(_))
        ));
        let other_setup = BootstrapSetup {
            register_id: Some("reg-2".to_owned()),
            ..reuse_setup.clone()
        };
        let other_port = boot_port(&reused);
        assert!(matches!(
            run(other_port.bootstrap_settings(&other_setup)),
            Err(PosError::Unavailable(_))
        ));
    }

    #[test]
    fn http_bootstrap_key_scopes_actor_and_replays() {
        let setup = BootstrapSetup {
            register_id: None,
            warehouse_id: Some("wh-1".to_owned()),
            bank_account_id: Some("bank-9".to_owned()),
            mode: "retail".to_owned(),
            register_name: None,
        };
        fn scoped(
            company: &str,
            assignment: &str,
            branch: Option<&str>,
            user: &str,
            warehouse: &str,
        ) -> HttpPosPort<SeatRec> {
            let receipt = format!(
                r#"{{"data":{{"id":"{company}","mode":"retail","registerId":"reg-1","registerName":"Main","warehouseId":"{warehouse}","bankAccountId":"bank-9","registerReused":false,"accountsCreated":[]}}}}"#
            );
            seat_port("", &receipt)
                .with_context(
                    erpx_client::Context::new(
                        company,
                        assignment,
                        1,
                        1,
                        branch.map(|value| value.to_owned()),
                        None,
                    )
                    .expect("context"),
                )
                .with_context_user(user)
        }
        fn key_of(port: &HttpPosPort<SeatRec>, setup: &BootstrapSetup) -> String {
            assert_eq!(
                run(port.bootstrap_settings(setup)),
                Ok("reg-1".to_owned())
            );
            let posts = port.transport.posts();
            assert_eq!(posts.len(), 1);
            head(&posts[0].2, "idempotency-key")
                .expect("key")
                .to_owned()
        }
        let first = key_of(
            &scoped("co-1", "asg-1", Some("br-1"), "user-1", "wh-1"),
            &setup,
        );
        assert_eq!(
            first,
            key_of(
                &scoped("co-1", "asg-1", Some("br-1"), "user-1", "wh-1"),
                &setup
            )
        );
        assert_ne!(
            first,
            key_of(
                &scoped("co-2", "asg-1", Some("br-1"), "user-1", "wh-1"),
                &setup
            )
        );
        assert_ne!(
            first,
            key_of(
                &scoped("co-1", "asg-2", Some("br-1"), "user-1", "wh-1"),
                &setup
            )
        );
        assert_ne!(
            first,
            key_of(
                &scoped("co-1", "asg-1", Some("br-2"), "user-1", "wh-1"),
                &setup
            )
        );
        assert_ne!(
            first,
            key_of(&scoped("co-1", "asg-1", None, "user-1", "wh-1"), &setup)
        );
        assert_ne!(
            first,
            key_of(
                &scoped("co-1", "asg-1", Some("br-1"), "user-2", "wh-1"),
                &setup
            )
        );
        let other = BootstrapSetup {
            warehouse_id: Some("wh-2".to_owned()),
            ..setup.clone()
        };
        assert_ne!(
            first,
            key_of(
                &scoped("co-1", "asg-1", Some("br-1"), "user-1", "wh-2"),
                &other
            )
        );
    }

    #[test]
    fn bootstrap_receipt_binds_every_field_and_created_bound() {
        let setup = BootstrapSetup {
            register_id: None,
            warehouse_id: Some("wh-1".to_owned()),
            bank_account_id: Some("bank-9".to_owned()),
            mode: "retail".to_owned(),
            register_name: None,
        };
        let ok = r#"{"data":{"id":"co-1","mode":"retail","registerId":"reg-1","registerName":"Main","warehouseId":"wh-1","bankAccountId":"bank-9","registerReused":false,"accountsCreated":[]}}"#;
        assert_eq!(
            bootstrap_receipt(ok, &setup, "co-1"),
            Ok("reg-1".to_owned())
        );
        let one = ok.replace(
            "\"accountsCreated\":[]",
            "\"accountsCreated\":[{\"id\":\"a-1\",\"code\":\"POS-BANK\",\"name\":\"Bank\",\"category\":\"asset\"}]",
        );
        assert_eq!(
            bootstrap_receipt(&one, &setup, "co-1"),
            Ok("reg-1".to_owned())
        );
        let exact_name = ok.replace(
            "\"registerName\":\"Main\"",
            &format!("\"registerName\":\"{}\"", "n".repeat(200)),
        );
        assert!(bootstrap_receipt(&exact_name, &setup, "co-1").is_ok());
        for body in [
            ok.replace(",\"registerName\":\"Main\"", ""),
            ok.replace("\"registerName\":\"Main\"", "\"registerName\":\"\""),
            ok.replace(
                "\"registerName\":\"Main\"",
                &format!("\"registerName\":\"{}\"", "n".repeat(201)),
            ),
            ok.replace(",\"warehouseId\":\"wh-1\"", ""),
            ok.replace("\"registerId\":\"reg-1\"", "\"registerId\":\"\""),
            ok.replace("\"mode\":\"retail\"", "\"mode\":1"),
            ok.replace(",\"registerReused\":false", ""),
            ok.replace("\"registerReused\":false", "\"registerReused\":\"yes\""),
            ok.replace("\"accountsCreated\":[]", "\"accountsCreated\":{}"),
            ok.replace("\"accountsCreated\":[]", "\"accountsCreated\":[\"a-1\"]"),
            ok.replace(
                "\"accountsCreated\":[]",
                "\"accountsCreated\":[{\"id\":\"a-1\",\"code\":\"POS-BANK\",\"name\":\"Bank\",\"category\":\"asset\",\"extra\":1}]",
            ),
            ok.replace(
                "\"accountsCreated\":[]",
                "\"accountsCreated\":[{\"id\":\"a-1\",\"code\":\"\",\"name\":\"Bank\",\"category\":\"asset\"}]",
            ),
            ok.replace(
                "\"accountsCreated\":[]",
                "\"accountsCreated\":[{\"id\":7,\"code\":\"POS-BANK\",\"name\":\"Bank\",\"category\":\"asset\"}]",
            ),
        ] {
            assert_eq!(
                bootstrap_receipt(&body, &setup, "co-1"),
                Err(PosError::Unavailable(
                    "POS setup receipt mismatch".to_owned()
                )),
                "{body}"
            );
        }
        let rows = |count: usize| {
            let created = (0..count)
                .map(|i| {
                    format!(
                        r#"{{"id":"a-{i}","code":"C{i}","name":"N{i}","category":"asset"}}"#
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            ok.replace(
                "\"accountsCreated\":[]",
                &format!("\"accountsCreated\":[{created}]"),
            )
        };
        assert!(bootstrap_receipt(&rows(11), &setup, "co-1").is_ok());
        assert!(bootstrap_receipt(&rows(12), &setup, "co-1").is_err());
    }

    #[test]
    fn http_bootstrap_mode_selection_and_setup_gates_skip_post() {
        fn boot_port(body: &str) -> HttpPosPort<SeatRec> {
            seat_port("", body)
                .with_context(
                    erpx_client::Context::new("co-1", "asg-1", 1, 1, None, None)
                        .expect("context"),
                )
                .with_context_user("user-1")
        }
        let setup = BootstrapSetup {
            register_id: None,
            warehouse_id: Some("wh-1".to_owned()),
            bank_account_id: Some("bank-9".to_owned()),
            mode: "retail".to_owned(),
            register_name: None,
        };
        for mode in ["", "Retail", " retail", "restaurant ", "dine_in", "takeaway"] {
            let port = boot_port("{}");
            let bad = BootstrapSetup {
                mode: mode.to_owned(),
                ..setup.clone()
            };
            assert!(
                matches!(run(port.bootstrap_settings(&bad)), Err(PosError::Invalid(_))),
                "{mode}"
            );
            assert!(port.transport.posts().is_empty(), "{mode}");
        }
        for bad in [
            BootstrapSetup {
                register_id: Some(String::new()),
                ..setup.clone()
            },
            BootstrapSetup {
                bank_account_id: Some(String::new()),
                ..setup.clone()
            },
            BootstrapSetup {
                register_name: Some("   ".to_owned()),
                ..setup.clone()
            },
            BootstrapSetup {
                register_name: Some("n".repeat(201)),
                ..setup.clone()
            },
        ] {
            let port = boot_port("{}");
            assert!(matches!(
                run(port.bootstrap_settings(&bad)),
                Err(PosError::Invalid(_))
            ));
            assert!(port.transport.posts().is_empty());
        }
        let restaurant_receipt = r#"{"data":{"id":"co-1","mode":"restaurant","registerId":"reg-7","registerName":"Main restaurant register","warehouseId":"wh-1","bankAccountId":"bank-9","registerReused":false,"accountsCreated":[]}}"#;
        let port = boot_port(restaurant_receipt);
        let restaurant = BootstrapSetup {
            mode: "restaurant".to_owned(),
            ..setup.clone()
        };
        assert_eq!(
            run(port.bootstrap_settings(&restaurant)),
            Ok("reg-7".to_owned())
        );
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.contains("\"mode\":\"restaurant\""));
    }

    #[test]
    fn http_bootstrap_key_scopes_mode_and_setup_choices() {
        fn key_of(setup: &BootstrapSetup) -> String {
            let register = setup.register_id.as_deref().unwrap_or("reg-1");
            let warehouse = setup.warehouse_id.as_deref().unwrap_or("wh-1");
            let bank = setup.bank_account_id.as_deref().unwrap_or("bank-9");
            let reused = setup.register_id.is_some();
            let mode = setup.mode.as_str();
            let receipt = format!(
                r#"{{"data":{{"id":"co-1","mode":"{mode}","registerId":"{register}","registerName":"Main","warehouseId":"{warehouse}","bankAccountId":"{bank}","registerReused":{reused},"accountsCreated":[]}}}}"#
            );
            let port = seat_port("", &receipt)
                .with_context(
                    erpx_client::Context::new(
                        "co-1",
                        "asg-1",
                        1,
                        1,
                        Some("br-1".to_owned()),
                        None,
                    )
                    .expect("context"),
                )
                .with_context_user("user-1");
            assert_eq!(
                run(port.bootstrap_settings(setup)),
                Ok(register.to_owned())
            );
            let posts = port.transport.posts();
            assert_eq!(posts.len(), 1);
            head(&posts[0].2, "idempotency-key")
                .expect("key")
                .to_owned()
        }
        let base = BootstrapSetup {
            register_id: None,
            warehouse_id: Some("wh-1".to_owned()),
            bank_account_id: Some("bank-9".to_owned()),
            mode: "retail".to_owned(),
            register_name: None,
        };
        let first = key_of(&base);
        assert!(valid_command_key(&first));
        assert_eq!(first, key_of(&base));
        let named = BootstrapSetup {
            register_name: Some("Main".to_owned()),
            ..base.clone()
        };
        let named_key = key_of(&named);
        assert_ne!(first, named_key);
        assert_eq!(
            named_key,
            key_of(&BootstrapSetup {
                register_name: Some("  Main  ".to_owned()),
                ..base.clone()
            })
        );
        assert_ne!(
            first,
            key_of(&BootstrapSetup {
                mode: "restaurant".to_owned(),
                ..base.clone()
            })
        );
        assert_ne!(
            first,
            key_of(&BootstrapSetup {
                register_id: Some("reg-9".to_owned()),
                ..base.clone()
            })
        );
        assert_ne!(
            first,
            key_of(&BootstrapSetup {
                bank_account_id: Some("bank-8".to_owned()),
                ..base.clone()
            })
        );
    }

    #[test]
    fn http_create_sale_modes_wire_nonce_and_receipt_binding() {
        fn reply(mode: &str) -> String {
            format!(
                r#"{{"data":{{"id":"11111111-1111-1111-1111-111111111111","version":1,"state":"open","shiftId":"shift-1","guests":2,"serviceMode":"{mode}","currency":"THB","idempotencyKey":"nonce-01"}}}}"#
            )
        }
        for mode in ["retail", "dine_in", "takeaway"] {
            let port = seat_port("", &reply(mode));
            assert_eq!(
                run(port.create_sale("shift-1", 2, mode, Some("THB"), "nonce-01")),
                Ok("11111111-1111-1111-1111-111111111111".to_owned())
            );
            let posts = port.transport.posts();
            assert_eq!(posts.len(), 1);
            assert!(posts[0]
                .1
                .starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/sale.create "));
            let body: serde_json::Value =
                serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
                    .expect("json body");
            assert_eq!(
                body,
                json!({"shiftId": "shift-1", "guests": 2, "serviceMode": mode, "currency": "THB"})
            );
            assert_eq!(head(&posts[0].2, "idempotency-key"), Some("nonce-01"));
        }
        for mode in ["restaurant", "dine-in", "", "Retail"] {
            let refused = seat_port("", "{}");
            assert!(
                matches!(
                    run(refused.create_sale("shift-1", 2, mode, Some("THB"), "nonce-01")),
                    Err(PosError::Invalid(_))
                ),
                "{mode}"
            );
            assert!(refused.transport.posts().is_empty(), "{mode}");
        }
        let ok = reply("retail");
        for body in [
            ok.replace("\"serviceMode\":\"retail\"", "\"serviceMode\":\"dine_in\""),
            ok.replace("\"serviceMode\":\"retail\"", "\"service_mode\":\"takeaway\""),
            ok.replace("\"shiftId\":\"shift-1\"", "\"shiftId\":\"shift-9\""),
            ok.replace("\"shiftId\":\"shift-1\"", "\"shift_id\":\"shift-9\""),
            ok.replace("\"guests\":2", "\"guests\":3"),
            ok.replace("\"state\":\"open\"", "\"state\":\"completed\""),
            ok.replace("\"state\":\"open\"", "\"status\":\"held\""),
            ok.replace("\"version\":1", "\"version\":2"),
            ok.replace("\"currency\":\"THB\"", "\"currency\":\"USD\""),
            ok.replace(
                "\"idempotencyKey\":\"nonce-01\"",
                "\"idempotencyKey\":\"nonce-09\"",
            ),
            ok.replace(
                "\"idempotencyKey\":\"nonce-01\"",
                "\"idempotency-key\":\"nonce-09\"",
            ),
            ok.replace("\"idempotencyKey\":\"nonce-01\"", "\"saleId\":\"sale-9\""),
            ok.replace("\"idempotencyKey\":\"nonce-01\"", "\"sale_id\":\"sale-9\""),
            ok.replace(
                "11111111-1111-1111-1111-111111111111",
                "sale-1",
            ),
            "{\"data\":\"sale-1\"}".to_owned(),
        ] {
            let refused = seat_port("", &body);
            assert!(
                matches!(
                    run(refused.create_sale("shift-1", 2, "retail", Some("THB"), "nonce-01")),
                    Err(PosError::Unavailable(_))
                ),
                "{body}"
            );
            assert_eq!(refused.transport.posts().len(), 1, "{body}");
        }
        let no_currency = seat_port("", &reply("takeaway"));
        assert_eq!(
            run(no_currency.create_sale("shift-1", 2, "takeaway", None, "nonce-01")),
            Ok("11111111-1111-1111-1111-111111111111".to_owned())
        );
        let lower = seat_port(
            "",
            &reply("takeaway").replace("\"currency\":\"THB\"", "\"currency\":\"thb\""),
        );
        assert!(matches!(
            run(lower.create_sale("shift-1", 2, "takeaway", None, "nonce-01")),
            Err(PosError::Unavailable(_))
        ));
        let short = seat_port("", &reply("retail"));
        assert!(matches!(
            run(short.create_sale("shift-1", 2, "retail", Some("THB"), "nonce-1")),
            Err(PosError::Invalid(_))
        ));
        assert!(short.transport.posts().is_empty());
    }

    #[test]
    fn http_save_register_modes_receipt_and_key_scope() {
        fn key_of(
            reply: &str,
            id: Option<&str>,
            warehouse: &str,
            name: &str,
            mode: &str,
            active: bool,
            version: i64,
        ) -> String {
            let port = seat_port("", reply);
            assert!(
                run(port.save_register(id, warehouse, name, mode, active, version)).is_ok()
            );
            let posts = port.transport.posts();
            assert_eq!(posts.len(), 1);
            head(&posts[0].2, "idempotency-key")
                .expect("key")
                .to_owned()
        }
        let created = r#"{"data":{"id":"reg-1","version":1}}"#;
        let port = seat_port("", created);
        assert_eq!(
            run(port.save_register(None, "wh-1", "Front", "retail", true, 0)),
            Ok("reg-1".to_owned())
        );
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        let body: serde_json::Value =
            serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..])
                .expect("json body");
        assert_eq!(
            body,
            json!({"warehouseId": "wh-1", "name": "Front", "mode": "retail", "active": true, "expectedVersion": 0})
        );
        let create_key = head(&posts[0].2, "idempotency-key")
            .expect("key")
            .to_owned();
        assert!(valid_command_key(&create_key));
        assert_eq!(
            create_key,
            key_of(created, None, "wh-1", "Front", "retail", true, 0)
        );
        let edited = r#"{"data":{"id":"reg-1","version":3}}"#;
        let edit_key = key_of(edited, Some("reg-1"), "wh-1", "Front", "retail", true, 2);
        assert_ne!(create_key, edit_key);
        assert_eq!(
            edit_key,
            key_of(edited, Some("reg-1"), "wh-1", "  Front  ", "retail", true, 2)
        );
        assert_ne!(
            edit_key,
            key_of(edited, Some("reg-1"), "wh-1", "Front", "restaurant", true, 2)
        );
        assert_ne!(
            edit_key,
            key_of(edited, Some("reg-1"), "wh-2", "Front", "retail", true, 2)
        );
        assert_ne!(
            edit_key,
            key_of(edited, Some("reg-1"), "wh-1", "Counter", "retail", true, 2)
        );
        assert_ne!(
            edit_key,
            key_of(edited, Some("reg-1"), "wh-1", "Front", "retail", false, 2)
        );
        for mode in ["dine_in", "takeaway", "", "Retail", " retail"] {
            let refused = seat_port("", "{}");
            assert!(
                matches!(
                    run(refused.save_register(None, "wh-1", "Front", mode, true, 0)),
                    Err(PosError::Invalid(_))
                ),
                "{mode}"
            );
            assert!(refused.transport.posts().is_empty(), "{mode}");
        }
        for (reply, id, version) in [
            (r#"{"data":{"id":"reg-9","version":3}}"#, Some("reg-1"), 2),
            (r#"{"data":{"id":"reg-1","version":2}}"#, Some("reg-1"), 2),
            (r#"{"data":{"id":"reg-1","version":4}}"#, Some("reg-1"), 2),
            (r#"{"data":{"id":"","version":1}}"#, None, 0),
            (r#"{"data":{"id":"reg-1"}}"#, None, 0),
        ] {
            let refused = seat_port("", reply);
            assert!(
                matches!(
                    run(refused.save_register(id, "wh-1", "Front", "retail", true, version)),
                    Err(PosError::Unavailable(_))
                ),
                "{reply}"
            );
            assert_eq!(refused.transport.posts().len(), 1, "{reply}");
        }
    }

    #[test]
    fn settings_register_mode_vocabulary_is_enforced() {
        let row = json!({"id": "reg-1", "name": "Front", "mode": "retail", "active": true, "warehouseId": "wh-1", "version": 1});
        assert_eq!(
            settings_register_of(&row).map(|register| register.mode),
            Some("retail".to_owned())
        );
        let mut restaurant = row.clone();
        restaurant["mode"] = json!("restaurant");
        assert_eq!(
            settings_register_of(&restaurant).map(|register| register.mode),
            Some("restaurant".to_owned())
        );
        for mode in ["dine_in", "takeaway", "", "Retail", " retail"] {
            let mut bad = row.clone();
            bad["mode"] = json!(mode);
            assert!(settings_register_of(&bad).is_none(), "{mode}");
        }
        let mut missing = row.clone();
        missing
            .as_object_mut()
            .expect("row object")
            .remove("mode");
        assert!(settings_register_of(&missing).is_none());
    }

    #[test]
    fn catalog_key_separates_absent_and_empty_registers() {
        fn edit(register_ids: Option<Vec<String>>) -> CatalogEdit {
            CatalogEdit {
                product_id: "p1".to_owned(),
                expected_version: 2,
                kind: "service".to_owned(),
                station: "Bar".to_owned(),
                category: String::new(),
                barcode: String::new(),
                tax_inclusive: true,
                enabled: true,
                register_ids,
                recipe_json: "[]".to_owned(),
                modifiers_json: "[]".to_owned(),
            }
        }
        let reply = r#"{"data":{"id":"p1","version":3}}"#;
        let absent_edit = edit(None);
        let absent = seat_port("", reply);
        assert_eq!(run(absent.save_catalog(&absent_edit)), Ok(()));
        let absent_key = head(&absent.transport.posts()[0].2, "idempotency-key")
            .expect("key")
            .to_owned();
        let empty_edit = edit(Some(Vec::new()));
        let empty = seat_port("", reply);
        assert_eq!(run(empty.save_catalog(&empty_edit)), Ok(()));
        let empty_key = head(&empty.transport.posts()[0].2, "idempotency-key")
            .expect("key")
            .to_owned();
        assert_ne!(absent_key, empty_key);
        assert!(
            absent.transport.posts()[0]
                .1
                .contains(r#""productId":"p1""#)
                && !absent.transport.posts()[0].1.contains("registerIds")
        );
        assert!(empty.transport.posts()[0].1.contains(r#""registerIds":[]"#));
        let retry_edit = edit(None);
        let retry = seat_port("", reply);
        assert_eq!(run(retry.save_catalog(&retry_edit)), Ok(()));
        assert_eq!(
            head(&retry.transport.posts()[0].2, "idempotency-key"),
            Some(absent_key.as_str())
        );
        let joined_edit = edit(Some(vec!["a,b".to_owned(), "c".to_owned()]));
        let joined = seat_port("", reply);
        assert_eq!(
            run(joined.save_catalog(&joined_edit)),
            Err(PosError::Invalid(
                "Review the register selections.".to_owned()
            ))
        );
        assert!(joined.transport.posts().is_empty());
    }

    #[test]
    fn initial_transition_refuses_separator_attachment_ids() {
        let port = seat_port("", r#"{"data":{"id":"cnt-1","version":3}}"#);
        assert_eq!(
            run(port.transition_initial_stock(
                "cnt-1",
                "submit",
                2,
                "",
                &["a,b".to_owned()]
            )),
            Err(PosError::Invalid(
                "Review the evidence attachments.".to_owned()
            ))
        );
        assert!(port.transport.posts().is_empty());
    }

    #[test]
    fn http_initial_stock_parses_and_transition_binds_version() {
        let key = "b".repeat(64);
        let body = format!(
            r#"{{"data":{{"companyId":"co-1","available":true,"currency":"THB","documentCurrency":"THB","contextKey":"{key}","unavailableReason":null,"canPrepare":true,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{{"warehouseId":"wh-1","productId":"pr-1","countDate":"2026-12-18"}},"readiness":{{"schemaAvailable":true,"postingConfigured":true,"accountingApproved":false,"varianceAccountAvailable":true,"postingPeriodAvailable":true}},"warehouses":[{{"id":"wh-1","name":"Store","branchId":"br-1"}}],"branches":[],"products":[{{"id":"pr-1","sku":"SKU-1","name":"Rice","unit":"kg","trackingMode":"none"}}],"record":{{"sourceKind":"pos-initial-physical-stock-count","id":"cnt-1","number":"CNT-1","status":"draft","version":2,"countDate":"2026-12-18","reason":"Opening count","warehouseId":"wh-1","warehouseName":"Store","productId":"pr-1","sku":"SKU-1","productName":"Rice","unit":"kg","trackingMode":"none","countedQuantity":"10","countedValue":"500","unitCost":"50","lots":[],"journalId":null,"canSubmit":true,"canApprove":false,"canPost":false,"canReject":false,"canCancel":true,"decisions":[]}}}}}}"#
        );
        let port = seat_port(&body, r#"{"data":{"id":"cnt-1","status":"submitted","version":3}}"#);
        let page = run(port.get_initial_record("cnt-1")).expect("initial parses");
        assert_eq!(page.sel_warehouse, "wh-1");
        assert!(page.record.as_ref().is_some_and(|record| record.can_submit));
        assert_eq!(run(port.transition_initial_stock("cnt-1", "submit", 2, "", &[])), Ok(()));
        let posts = port.transport.posts();
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/initial-physical-stock/cnt-1/submit "));
        let refused = seat_port("", r#"{"data":{"id":"cnt-1","status":"submitted","version":2}}"#);
        assert!(matches!(run(refused.transition_initial_stock("cnt-1", "submit", 2, "", &[])), Err(PosError::Unavailable(_))));
        let bad_reason = seat_port("", "{}");
        assert!(matches!(run(bad_reason.transition_initial_stock("cnt-1", "approve", 2, "x", &[])), Err(PosError::Invalid(_))));
        assert!(bad_reason.transport.posts().is_empty());
        let wrong_id = seat_port(&body, "{}");
        assert!(matches!(run(wrong_id.get_initial_record("cnt-9")), Err(PosError::Unavailable(_))));
        let foreign_kind = seat_port(&body.replace("pos-initial-physical-stock-count", "initial-physical-stock-count"), "{}");
        assert!(matches!(run(foreign_kind.get_initial_record("cnt-1")), Err(PosError::Unavailable(_))));
        let foreign_kind = seat_port(&body.replace("pos-initial-physical-stock-count", "initial-physical-stock-count"), "{}");
        assert!(matches!(run(foreign_kind.get_initial_stock(None, None, None)), Err(PosError::Unavailable(_))));
        let numeric_key = body.replace(&format!("\"contextKey\":\"{key}\""), "\"contextKey\":7");
        let refused_key = seat_port(&numeric_key, "{}");
        assert!(matches!(run(refused_key.get_initial_record("cnt-1")), Err(PosError::Unavailable(_))));
        let absent = r#"{"data":{"companyId":"co-1","available":false,"currency":null,"documentCurrency":null,"contextKey":null,"unavailableReason":"purchase-required","canPrepare":false,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{"warehouseId":null,"productId":null,"countDate":null},"readiness":{"schemaAvailable":false,"postingConfigured":false,"accountingApproved":false,"varianceAccountAvailable":false,"postingPeriodAvailable":false},"warehouses":[],"branches":[],"products":[],"record":null}}"#;
        let absent_port = seat_port(absent, "{}");
        let view = run(absent_port.get_initial_stock(None, None, None)).expect("absent initial parses");
        assert_eq!(view.context_key, None);
        assert_eq!(view.unavailable_reason, "purchase-required");
        assert!(view.record.is_none());
        let promised = absent.replace("\"contextKey\":null", &format!("\"contextKey\":\"{key}\""));
        let refused_promised = seat_port(&promised, "{}");
        assert!(matches!(run(refused_promised.get_initial_stock(None, None, None)), Err(PosError::Unavailable(_))));
        let missing_key = absent.replace("\"contextKey\":null,", "");
        let refused_missing = seat_port(&missing_key, "{}");
        assert!(matches!(run(refused_missing.get_initial_stock(None, None, None)), Err(PosError::Unavailable(_))));
    }

    #[test]
    fn http_startup_and_initial_stock_bind_context_company() {
        let context =
            erpx_client::Context::new("co-1", "asg-1", 1, 1, None, None).expect("test context");
        let absent_startup = r#"{"data":{"prerequisites":{"companyId":"co-1","available":false,"configured":null,"contextKey":null,"canCreateChart":false,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"unsupportedExistingMapping":false,"unavailableReason":"purchase-required","charts":[],"accounts":[],"periods":[],"rates":[]},"mapping":{"companyId":"co-1","available":false,"configured":null,"version":null,"canConfigure":false,"contextKey":null,"configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unsupportedExistingMapping":false,"unavailableReason":"authority-required"},"workspace":{"companyId":"co-1","available":false,"contextKey":null,"documentCurrency":null,"canCreateWarehouse":false,"canCreateProduct":false,"canPrepareInitialStock":false,"canBootstrap":false,"canConfigureCatalogue":false,"canApproveAccounting":false,"configured":null,"settingsVersion":null,"accountingPrepared":false,"accountingApproved":false,"unavailableReason":"posting-setup-required","bankAccounts":[],"branches":[],"warehouses":[],"products":[],"registers":[]}}}"#;
        let foreign_startup = absent_startup.replace("co-1", "co-9");
        let port = seat_port(&foreign_startup, "{}").with_context(context.clone());
        assert!(matches!(run(port.get_startup()), Err(PosError::Unavailable(_))));
        let port = seat_port(absent_startup, "{}").with_context(context.clone());
        assert!(run(port.get_startup()).is_ok());
        let absent_initial = r#"{"data":{"companyId":"co-1","available":false,"currency":null,"documentCurrency":null,"contextKey":null,"unavailableReason":"purchase-required","canPrepare":false,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{"warehouseId":null,"productId":null,"countDate":null},"readiness":{"schemaAvailable":false,"postingConfigured":false,"accountingApproved":false,"varianceAccountAvailable":false,"postingPeriodAvailable":false},"warehouses":[],"branches":[],"products":[],"record":null}}"#;
        let foreign_initial = absent_initial.replace("co-1", "co-9");
        let port = seat_port(&foreign_initial, "{}").with_context(context.clone());
        assert!(matches!(
            run(port.get_initial_stock(None, None, None)),
            Err(PosError::Unavailable(_))
        ));
        let port = seat_port(absent_initial, "{}").with_context(context);
        assert!(run(port.get_initial_stock(None, None, None)).is_ok());
    }

    #[test]
    fn http_room_reviews_parse_and_receipt_binds_stage() {
        let body = r#"{"data":[{"id":"rr-1","company_id":"co-1","branch_id":"br-1","sale_id":"sale-1","property_id":"prop-1","sale_version":3,"property_version":1,"restock_line_ids_json":"[]","number":"POS_1","state":"requested","version":1,"reason":"Wrong charge","amount_minor":5000,"requested_by":"user-1","pos_approved_by":null,"created_by":"user-2","charged_by":null,"updated_at":1,"source_current":true,"stage":"pos","canAct":true,"canApprove":true,"reasonDisabled":null}]}"#;
        let port = seat_port(body, r#"{"data":{"id":"rr-1","state":"pos_approved","version":2,"saleId":"sale-1"}}"#);
        let rows = run(port.list_room_charge_reviews(None)).expect("room rows");
        assert_eq!(rows.len(), 1);
        assert!(rows[0].can_approve);
        assert_eq!(run(port.review_room_charge("room_charge_reversal.approve_pos", "rr-1", 1, "Checked the folio")), Ok(()));
        let posts = port.transport.posts();
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/room_charge_reversal.approve_pos "));
        let wrong_state = seat_port("", r#"{"data":{"id":"rr-1","state":"rejected","version":2,"saleId":"sale-1"}}"#);
        assert!(matches!(run(wrong_state.review_room_charge("room_charge_reversal.approve_pos", "rr-1", 1, "Checked the folio")), Err(PosError::Unavailable(_))));
        let short_reason = seat_port("", "{}");
        assert!(matches!(run(short_reason.review_room_charge("room_charge_reversal.approve_pos", "rr-1", 1, "x")), Err(PosError::Invalid(_))));
        assert!(short_reason.transport.posts().is_empty());
    }

    #[test]
    fn http_room_reviews_bind_company_and_property() {
        let body = r#"{"data":[{"id":"rr-1","company_id":"co-1","branch_id":"br-1","sale_id":"sale-1","property_id":"prop-1","number":"POS_1","state":"requested","version":1,"reason":"Wrong charge","amount_minor":5000,"requested_by":"user-1","source_current":true,"stage":"pos","canAct":true,"canApprove":true,"reasonDisabled":null}]}"#;
        let context =
            erpx_client::Context::new("co-1", "asg-1", 1, 1, None, None).expect("test context");
        let foreign = seat_port(&body.replace("\"company_id\":\"co-1\"", "\"company_id\":\"co-9\""), "{}")
            .with_context(context.clone());
        assert_eq!(
            run(foreign.list_room_charge_reviews(None)),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let missing = seat_port(&body.replace("\"company_id\":\"co-1\",", ""), "{}")
            .with_context(context.clone());
        assert_eq!(
            run(missing.list_room_charge_reviews(None)),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let wrong_property = seat_port(body, "{}").with_context(context.clone());
        assert_eq!(
            run(wrong_property.list_room_charge_reviews(Some("prop-2"))),
            Err(PosError::Unavailable("room-charge property mismatch".to_owned()))
        );
        let right = seat_port(body, "{}").with_context(context);
        let rows = run(right.list_room_charge_reviews(Some("prop-1"))).expect("room rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].property_id, "prop-1");
    }

    #[test]
    fn http_receipt_pending_and_package_parse_front_workspace() {
        let body = r#"{"data":{"payments":[{"id":"pay-1","method":"transfer","state":"pending","amount_minor":7000,"reference":"REF-1","sale_id":"sale-1","version":2},{"id":"pay-2","method":"cash","state":"succeeded","amount_minor":100,"version":1}],"transferEvidence":[{"id":"bank-1","transaction_date":"2026-12-18","external_id":"EXT-1","amount_minor":7000,"version":1}],"permissions":{"finance.approve":true,"pos.sell":true},"purchases":{"pos.sales":{"newWork":false,"settleExisting":true}},"receipt":{"schema":1,"saleId":"sale-1","number":"POS_1","currency":"THB","businessDate":"2026-12-18","issuer":{"companyName":"Acme Co","registerName":"Front"},"customer":{"name":"Nida","phone":"081-111-2222","notification_email":"nida@example.test","address_json":"{\"line1\":\"12 Rama Rd\",\"city\":\"Bangkok\",\"postalCode\":\"10110\",\"countryCode\":\"TH\"}"},"lines":[{"id":"ln-1","name":"Rice","quantity_milli":2000,"subtotal_minor":10000,"tax_minor":700,"modifiers_json":"[{\"id\":\"opt-1\",\"name\":\"Extra spicy\",\"priceMinor\":0}]","note":"Less oil"}],"payments":[{"id":"pay-1","method":"cash","amount_minor":10700,"tendered_minor":11000}],"subtotalMinor":10000,"discountMinor":0,"taxMinor":700,"totalMinor":10700,"roomCharge":null}}}"#;
        let port = seat_port(body, "{}");
        let page = run(port.list_pending_transfers()).expect("pending parses");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].reference, "REF-1");
        assert!(page.can_verify && page.can_cancel);
        let notice = run(port.get_package()).expect("package parses");
        assert_eq!(notice, Some(PackageNotice { new_work: false, settle_existing: true }));
        let receipt = run(port.get_receipt("sale-1")).expect("receipt parses");
        let receipt = receipt.expect("receipt present");
        assert_eq!(receipt.company_name, "Acme Co");
        assert_eq!(receipt.total_minor, 10700);
        assert_eq!(receipt.payments[0].tendered_minor, Some(11000));
        assert_eq!(receipt.customer_name, "Nida");
        assert_eq!(receipt.customer_phone, "081-111-2222");
        assert_eq!(receipt.customer_email, "nida@example.test");
        assert_eq!(receipt.customer_address, "12 Rama Rd Bangkok 10110 TH");
        assert_eq!(receipt.lines[0].note, "Less oil");
        assert!(receipt.lines[0].modifiers_json.contains("Extra spicy"));
    }

    #[test]
    fn http_holding_package_company_scope() {
        let wrong = r#"{"data":{"companyId":"company-9","userId":"user-1","purchases":{"pos.sales":{"newWork":false,"settleExisting":true}}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, wrong, 200, ""));
        assert_eq!(
            run(port.get_package()),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        assert!(port.transport.gets()[0]
            .1
            .ends_with("/pos/front-workspace"));
        let right = wrong.replace("company-9", "company-1");
        let port = pair_port(PairRec::new(200, &right, 200, ""));
        assert_eq!(
            run(port.get_package()),
            Ok(Some(PackageNotice {
                new_work: false,
                settle_existing: true
            }))
        );
        let unscoped = r#"{"data":{"userId":"user-1","purchases":{"pos.sales":{"newWork":false,"settleExisting":true}}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, unscoped, 200, ""));
        assert_eq!(
            run(port.get_package()),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let no_context = right.replace(
            r#""context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}"#,
            r#""context":{"branchSlug":"main"}"#,
        );
        let port = pair_port(PairRec::new(200, &no_context, 200, ""));
        assert_eq!(
            run(port.get_package()),
            Err(PosError::Unavailable("workspace context mismatch".to_owned()))
        );
        let port = pair_port(PairRec::new(403, &right, 200, ""));
        assert_eq!(run(port.get_package()), Err(PosError::Forbidden));
    }

    #[test]
    fn http_pending_transfers_bind_front_company_branch_identity() {
        let right = r#"{"data":{"companyId":"company-1","userId":"user-1","payments":[{"id":"pay-1","method":"transfer","state":"pending","amount_minor":7000,"reference":"REF-1","sale_id":"sale-1","version":2}],"transferEvidence":[{"id":"bank-1","transaction_date":"2026-12-18","external_id":"EXT-1","amount_minor":7000,"version":1}],"permissions":{"finance.approve":true,"pos.sell":true}},"context":{"userId":"user-1","holdingId":"holding-1","companyId":"company-1","assignmentId":"assign-1","revision":1,"assignmentVersion":1,"branchSlug":"main"}}"#;
        let port = pair_port(PairRec::new(200, right, 200, ""));
        let page = run(port.list_pending_transfers()).expect("pending parses");
        assert_eq!(page.items.len(), 1);
        assert!(page.can_verify && page.can_cancel);
        let foreign = pair_port(PairRec::new(200, &right.replace("company-1", "company-9"), 200, ""));
        assert_eq!(
            run(foreign.list_pending_transfers()),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let unscoped = pair_port(PairRec::new(200, &right.replace("\"companyId\":\"company-1\",", ""), 200, ""));
        assert_eq!(
            run(unscoped.list_pending_transfers()),
            Err(PosError::Unavailable("workspace company mismatch".to_owned()))
        );
        let wrong_branch = pair_port(PairRec::new(200, &right.replace("\"branchSlug\":\"main\"", "\"branchSlug\":\"other\""), 200, ""));
        assert_eq!(
            run(wrong_branch.list_pending_transfers()),
            Err(PosError::Unavailable("workspace branch mismatch".to_owned()))
        );
    }

    #[test]
    fn http_initial_flow_parses_and_assign_binds_receipt() {
        let body = r#"{"data":{"kind":"stock_count","recordId":"cnt-1","recordVersion":2,"version":3,"defaultsRevision":1,"state":"open","canManage":true,"canAct":false,"blocker":null,"current":null,"next":null,"steps":[{"key":"submit","action":"Submit count","role":"stock","teamName":"Stock","primary":null,"candidates":[{"userId":"user-9","name":"Mali","teamId":null,"teamName":"Stock"}],"status":"current","blocker":null},{"key":"approve","action":"Approve count","role":"stock","teamName":"Stock","primary":{"userId":"user-8","name":"Somsri","teamId":null,"teamName":"Stock"},"candidates":[],"status":"recorded","blocker":null}],"history":[]}}"#;
        let port = seat_port(body, r#"{"data":{"id":"cnt-1","version":4}}"#);
        let flow = run(port.get_initial_flow("cnt-1")).expect("flow parses").expect("flow present");
        assert!(flow.can_manage);
        assert_eq!(flow.version, 3);
        assert_eq!(flow.steps.len(), 2);
        assert_eq!(flow.steps[0].candidates[0].name, "Mali");
        assert_eq!(flow.steps[1].primary_name, "Somsri");
        assert_eq!(run(port.assign_initial_flow("cnt-1", "submit", "user-9", 3, 2, "Mali owns submission")), Ok(()));
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/initial-physical-stock/cnt-1/flow "));
        let wrong_kind = seat_port(&body.replace("stock_count", "expense"), "{}");
        assert!(matches!(run(wrong_kind.get_initial_flow("cnt-1")), Err(PosError::Unavailable(_))));
        let wrong_receipt = seat_port("", r#"{"data":{"id":"cnt-9","version":4}}"#);
        assert!(matches!(run(wrong_receipt.assign_initial_flow("cnt-1", "submit", "user-9", 3, 2, "Mali owns submission")), Err(PosError::Unavailable(_))));
        let short_reason = seat_port("", "{}");
        assert!(matches!(run(short_reason.assign_initial_flow("cnt-1", "submit", "user-9", 3, 2, "x")), Err(PosError::Invalid(_))));
        assert!(short_reason.transport.posts().is_empty());
    }

    #[test]
    fn provider_pages_parse_and_fail_closed() {
        let conn_body = r#"{"data":{"companyId":"co1","branchId":null,"connection":{"account_id":"acct_1","livemode":false,"state":"ready","version":3,"charges_enabled":true,"payouts_enabled":true,"card_enabled":true,"promptpay_enabled":false,"onboarding_url":"https://connect.example.test/onboard"},"jobs":[{"id":"job-1","kind":"refund","record_id":"rf-1","state":"exception","last_error":"POS_PROVIDER_REFUND_EMAIL_RESTRICTED","refund_version":2},{"id":"job-2","kind":"stripe_native_connect","record_id":"job-2","state":"running","last_error":null}],"permissions":{"pos.payments.configure":true,"finance.approve":false,"pos.approve":true}},"context":{"companyId":"co1","permissions":[]}}"#;
        let port = seat_port(conn_body, "{}");
        let page = run(port.get_provider_connection()).expect("provider connection parses");
        assert_eq!(page.company_id, "co1");
        assert!(page.branch_id.is_none());
        let conn = page.connection.expect("connection present");
        assert_eq!(conn.account_id, "acct_1");
        assert_eq!(conn.version, 3);
        assert!(conn.charges_enabled && !conn.promptpay_enabled);
        assert_eq!(page.jobs.len(), 2);
        assert_eq!(page.jobs[0].refund_version, Some(2));
        assert!(page.can_configure_provider && page.can_approve && !page.can_finance_approve);
        let missing_jobs = seat_port(
            r#"{"data":{"companyId":"co1","connection":null},"context":{}}"#,
            "{}",
        );
        assert!(matches!(
            run(missing_jobs.get_provider_connection()),
            Err(PosError::Unavailable(_))
        ));
        let bad_conn = seat_port(
            &conn_body.replace("\"version\":3", "\"version\":0"),
            "{}",
        );
        assert!(matches!(
            run(bad_conn.get_provider_connection()),
            Err(PosError::Unavailable(_))
        ));
        let settle_body = r#"{"data":{"companyId":"co1","branchId":null,"settlementConnection":{"account_id":"acct_1","livemode":false,"version":3},"settlements":[{"id":"st-1","kind":"payout","provider_id":"po_1","amount_minor":5000,"fee_minor":0,"currency":"THB","state":"paid","journal_id":"j-1","bank_transaction_id":null,"version":2},{"id":"st-2","kind":"balance","provider_id":"txn_1","amount_minor":700,"fee_minor":20,"currency":"THB","state":"unmapped","journal_id":null,"bank_transaction_id":null,"version":1}],"bankTransactions":[{"id":"bank-1","transaction_date":"2026-12-18","description":"Stripe payout","amount_minor":5000,"currency":"THB","version":4}],"permissions":{"finance.approve":true}},"context":{"companyId":"co1"}}"#;
        let sport = seat_port(settle_body, "{}");
        let page = run(sport.get_settlements()).expect("settlements parse");
        assert_eq!(page.connection_version, Some(3));
        assert_eq!(page.settlements.len(), 2);
        assert_eq!(page.settlements[0].journal_id.as_deref(), Some("j-1"));
        assert!(page.settlements[0].bank_transaction_id.is_none());
        assert_eq!(page.bank_rows.len(), 1);
        assert_eq!(page.bank_rows[0].version, 4);
        assert!(page.can_finance_approve);
        let no_fee = seat_port(&settle_body.replace("\"fee_minor\":0,", ""), "{}");
        assert!(matches!(
            run(no_fee.get_settlements()),
            Err(PosError::Unavailable(_))
        ));
    }

    #[test]
    fn http_connect_provider_wire_and_receipt() {
        let queued = r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","queued":true,"operation":"connection.create"}}"#;
        let port = seat_port("", queued);
        assert_eq!(
            run(port.connect_provider(false, false)),
            Ok("11111111-1111-1111-1111-111111111111".to_owned())
        );
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0]
            .1
            .starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/connection.create "));
        let body: serde_json::Value =
            serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..]).expect("json");
        assert_eq!(body, json!({"livemode": false}));
        assert!(posts[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && !value.is_empty()));
        let wrong_op = seat_port(
            "",
            r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","queued":true,"operation":"connection.refresh"}}"#,
        );
        assert!(matches!(
            run(wrong_op.connect_provider(false, false)),
            Err(PosError::Unavailable(_))
        ));
        let with_version = seat_port(
            "",
            r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","version":2,"queued":true,"operation":"connection.refresh"}}"#,
        );
        assert!(matches!(
            run(with_version.connect_provider(true, true)),
            Err(PosError::Unavailable(_))
        ));
    }

    #[test]
    fn http_exception_commands_wire_validate_and_receipt() {
        let refused = seat_port("", "{}");
        assert!(matches!(
            run(refused.attach_exception_provider("job-1", "pi_123", "2026-12-18", "Stripe confirmed refund")),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.attach_exception_provider("job-1", "re_123", "2026-02-30", "Stripe confirmed refund")),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.attach_exception_provider("job-1", "re_123", "2026-12-18", "x")),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.retry_exception("job-1", "2026-12-18", "Retry original refund", Some("payer@example.com"), None)),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.retry_exception("job-1", "2026-12-18", "Retry original refund", None, Some(2))),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.retry_exception("job-1", "2026-12-18", "Retry original refund", Some("payer@"), Some(2))),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.posts().is_empty());
        let port = seat_port("", r#"{"data":{"id":"job-1"}}"#);
        assert_eq!(
            run(port.attach_exception_provider("job-1", "re_123", "2026-12-18", "Stripe confirmed refund")),
            Ok(())
        );
        assert_eq!(
            run(port.retry_exception("job-1", "2026-12-18", "Retry original refund", Some("payer@example.com"), Some(2))),
            Ok(())
        );
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 2);
        assert!(posts[0]
            .1
            .starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/exception.attach_provider "));
        assert!(posts[1]
            .1
            .starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/exception.retry "));
        let body: serde_json::Value =
            serde_json::from_str(&posts[1].1[posts[1].1.find('{').expect("body")..]).expect("json");
        assert_eq!(body["refundInstructionsEmail"], "payer@example.com");
        assert_eq!(body["expectedRefundVersion"], 2);
        let wrong = seat_port("", r#"{"data":{"id":"job-9"}}"#);
        assert!(matches!(
            run(wrong.retry_exception("job-1", "2026-12-18", "Retry original refund", None, None)),
            Err(PosError::Unavailable(_))
        ));
    }

    #[test]
    fn http_settlement_commands_wire_validate_and_receipt() {
        let refused = seat_port("", "{}");
        assert!(matches!(
            run(refused.refresh_settlements(0, "2026-12-18", "Refresh fees")),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.map_settlement("st-1", 1, "", "Posted journal")),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.match_settlement("st-1", 1, "bank-1", 0, "Bank arrived")),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.posts().is_empty());
        let queued =
            r#"{"data":{"id":"22222222-2222-2222-2222-222222222222","queued":true,"operation":"settlement.refresh"}}"#;
        let port = seat_port("", queued);
        assert_eq!(
            run(port.refresh_settlements(3, "2026-12-18", "Refresh verified fees")),
            Ok("22222222-2222-2222-2222-222222222222".to_owned())
        );
        let id_port = seat_port("", r#"{"data":{"id":"st-1"}}"#);
        assert_eq!(
            run(id_port.map_settlement("st-1", 1, "j-9", "Posted external journal")),
            Ok(())
        );
        assert_eq!(
            run(id_port.match_settlement("st-1", 2, "bank-1", 4, "Payout reached bank")),
            Ok(())
        );
        let posts = id_port.transport.posts();
        assert_eq!(posts.len(), 2);
        assert!(posts[0]
            .1
            .starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/settlement.map_external "));
        assert!(posts[1]
            .1
            .starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/settlement.match "));
        let body: serde_json::Value =
            serde_json::from_str(&posts[1].1[posts[1].1.find('{').expect("body")..]).expect("json");
        assert_eq!(body["bankTransactionId"], "bank-1");
        assert_eq!(body["bankVersion"], 4);
        let wrong = seat_port("", r#"{"data":{"id":"st-9"}}"#);
        assert!(matches!(
            run(wrong.map_settlement("st-1", 1, "j-9", "Posted external journal")),
            Err(PosError::Unavailable(_))
        ));
    }

    #[test]
    fn http_discount_sale_wire_and_receipt() {
        let port = seat_port("", r#"{"data":{"id":"sale-1","version":4}}"#);
        assert_eq!(run(port.discount_sale("sale-1", 3, 500)), Ok(()));
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/sale.discount "));
        let body: serde_json::Value =
            serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..]).expect("json");
        assert_eq!(
            body,
            json!({"id": "sale-1", "expectedVersion": 3, "amountMinor": 500})
        );
        assert!(posts[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && !value.is_empty()));
        let clearing = seat_port("", r#"{"data":{"id":"sale-1","version":4}}"#);
        assert_eq!(run(clearing.discount_sale("sale-1", 3, 0)), Ok(()));
        let mismatched = seat_port("", r#"{"data":{"id":"sale-1","version":99}}"#);
        assert!(matches!(
            run(mismatched.discount_sale("sale-1", 3, 500)),
            Err(PosError::Unavailable(_))
        ));
        let refused = seat_port("", "{}");
        assert!(matches!(
            run(refused.discount_sale("sale-1", 3, -1)),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.discount_sale("sale-1", 3, 100_000_000_000)),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.discount_sale("sale-1", 0, 500)),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.discount_sale("", 3, 500)),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.posts().is_empty());
    }

    #[test]
    fn http_approve_discount_wire_and_receipt() {
        let port = seat_port("", r#"{"data":{"id":"sale-1"}}"#);
        assert_eq!(
            run(port.approve_sale_discount("sale-1", 3, "  Manager reviewed  ")),
            Ok(())
        );
        let posts = port.transport.posts();
        assert_eq!(posts.len(), 1);
        assert!(posts[0]
            .1
            .starts_with("http://pos.test/api/v1/holdings/acme/pos/commands/sale.approve_discount "));
        let body: serde_json::Value =
            serde_json::from_str(&posts[0].1[posts[0].1.find('{').expect("body")..]).expect("json");
        assert_eq!(
            body,
            json!({"id": "sale-1", "expectedVersion": 3, "reason": "Manager reviewed"})
        );
        assert!(posts[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && !value.is_empty()));
        let with_version = seat_port("", r#"{"data":{"id":"sale-1","version":4}}"#);
        assert!(matches!(
            run(with_version.approve_sale_discount("sale-1", 3, "Manager reviewed")),
            Err(PosError::Unavailable(_))
        ));
        let wrong = seat_port("", r#"{"data":{"id":"sale-9"}}"#);
        assert!(matches!(
            run(wrong.approve_sale_discount("sale-1", 3, "Manager reviewed")),
            Err(PosError::Unavailable(_))
        ));
        let refused = seat_port("", "{}");
        assert!(matches!(
            run(refused.approve_sale_discount("sale-1", 3, "x")),
            Err(PosError::Invalid(_))
        ));
        assert!(matches!(
            run(refused.approve_sale_discount("sale-1", 0, "Manager reviewed")),
            Err(PosError::Invalid(_))
        ));
        assert!(refused.transport.posts().is_empty());
    }

    #[test]
    fn bare_port_discount_defaults_fail_closed() {
        let port = BarePort;
        assert!(matches!(
            run(port.discount_sale("sale-1", 1, 500)),
            Err(PosError::Unavailable(_))
        ));
        assert!(matches!(
            run(port.approve_sale_discount("sale-1", 1, "Manager reviewed")),
            Err(PosError::Unavailable(_))
        ));
    }

    #[test]
    fn safe_return_path_mirrors_login_next_contract() {
        assert_eq!(
            safe_return_path("/holdings/acme/pos?tab=sales#top").as_deref(),
            Some("/holdings/acme/pos?tab=sales#top")
        );
        assert_eq!(
            safe_return_path("/platform/admin/users").as_deref(),
            Some("/platform/admin/users")
        );
        assert_eq!(
            safe_return_path("/holdings/acme/pos/../sales").as_deref(),
            Some("/holdings/acme/sales")
        );
        assert_eq!(
            safe_return_path("/holdings/acme/%2e%2e/login").as_deref(),
            Some("/holdings/login")
        );
        let scoped =
            "/holdings/acme/branches/bangkok/departments/operations/home?tag=delivery&filter=a%2Fb#current%2Fitem";
        assert_eq!(safe_return_path(scoped).as_deref(), Some(scoped));
        for rejected in [
            "",
            "https://evil.example",
            "https://evil.test/holdings/acme/pos",
            "//evil.example",
            "//evil.test/holdings/acme/pos",
            "/\\evil.example",
            "/api/v1/delete",
            "/api/auth/session",
            "/login",
            "/login?next=%2Fholdings%2Facme%2Fpos",
            "/access?reason=expired",
            "/holdings",
            "/holdings/",
            "/holdings/%2f%2fevil.example",
            "/holdings/%2e%2e/access",
            "/holdings/acme/%2Fetc",
            "/holdings/acme/pos tab",
            "/holdings/acme\rhome",
            "/holdings/acme\\pos",
            "/holdings/acme/%5cfoo",
            "/holdings/acme/%00home",
            "/holdings/acme/..",
            "/holdings/../../api/auth/sign-out",
            "/holdings//pos",
        ] {
            assert_eq!(safe_return_path(rejected), None, "{rejected}");
        }
        assert_eq!(
            safe_return_path(&format!("/holdings/acme/{}", "a".repeat(2000))),
            None
        );
        assert_eq!(safe_return_path(&"x".repeat(2001)), None);
    }

    #[test]
    fn login_href_escapes_safe_next_and_drops_unsafe() {
        assert_eq!(
            login_href("/holdings/acme/pos?tab=sales"),
            "/login?next=%2Fholdings%2Facme%2Fpos%3Ftab%3Dsales"
        );
        assert_eq!(login_href("https://evil.test/holdings/acme/pos"), "/login");
        assert_eq!(login_href("/login"), "/login");
        assert_eq!(
            login_href("/holdings/acme/%2e%2e/login"),
            "/login?next=%2Fholdings%2Flogin"
        );
    }

    #[test]
    fn day_closes_require_exact_branch_context() {
        let body = r#"{"rows":[{"id":"dc1","company_id":"co1","branch_id":"bkk","business_date":"2026-12-17","currency":"THB","state":"prepared","prepared_by":"u1","confirmed_by":null,"version":"1","snapshot_json":"{}"}]}"#;
        let page = closes_page_of(body, Some("co1"), Some("bkk")).expect("matching branch parses");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].branch_id, "bkk");
        assert_eq!(
            closes_page_of(body, Some("co1"), Some("other")),
            Err(PosError::Unavailable("malformed day close row".to_owned()))
        );
        assert_eq!(
            closes_page_of(body, Some("co9"), Some("bkk")),
            Err(PosError::Unavailable("malformed day close row".to_owned()))
        );
        let wide = closes_page_of(body, Some("co1"), None).expect("unscoped branch parses");
        assert_eq!(wide.items.len(), 1);
    }

    #[test]
    fn product_entry_reads_switcher_choices_and_directs_sole_pos_workspace() {
        let href = "https://acme.example.test/launch?companyId=c1&app=pos";
        let body = r#"{"data":{"user":{"id":"u1","name":"User","email":"u@example.test"},"workspaces":[{"key":"https://finance.example.test/launch","kind":"work","productId":"finance","companyId":"c9","target":"/holdings/acme/finance","scope":{"kind":"holding","holdingSlug":"acme"}},{"key":"__HREF__","kind":"work","productId":"pos","companyId":"c1","target":"/holdings/acme/pos","scope":{"kind":"holding","holdingSlug":"acme"}},{"key":"https://admin.example.test/launch","kind":"admin","productId":"admin","companyId":"c1","target":"/admin","scope":{"kind":"holding","holdingSlug":"acme"}}],"workspace":null,"roles":[],"revision":0,"provider":null}}"#
            .replace("__HREF__", href);
        let entry_port = seat_port(&body, "{}");
        let choices = run(entry_port.product_entry_choices()).expect("entry choices");
        assert_eq!(
            choices,
            vec![ProductEntryChoice {
                product_id: "pos".to_owned(),
                href: href.to_owned(),
                holding_slug: "acme".to_owned(),
            }]
        );
        let calls = entry_port.transport.calls.lock().expect("calls lock").clone();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/api/v1/account/switcher-context"));
        let holding = ProductEntryHolding {
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
        };
        assert_eq!(
            direct_product_entry_href("pos", &choices, Some(&holding)),
            Some(href.to_owned())
        );
        assert_eq!(
            direct_product_entry_href("pos", &choices, None),
            Some(href.to_owned())
        );
        let cross = ProductEntryHolding {
            holding_slug: "northstar".to_owned(),
            origin: "https://northstar.example.test".to_owned(),
        };
        assert_eq!(direct_product_entry_href("pos", &choices, Some(&cross)), None);
        assert_eq!(direct_product_entry_href("apps", &choices, None), None);
        assert_eq!(direct_product_entry_href("account", &choices, None), None);
        let mut two = choices.clone();
        two.push(choices[0].clone());
        assert_eq!(direct_product_entry_href("pos", &two, None), None);
        assert_eq!(direct_product_entry_href("pos", &[], None), None);
    }

    #[test]
    fn product_entry_direct_rejects_unsafe_hrefs_and_maps_session_errors() {
        let base = ProductEntryChoice {
            product_id: "pos".to_owned(),
            href: "/holdings/acme/pos".to_owned(),
            holding_slug: "acme".to_owned(),
        };
        assert_eq!(
            direct_product_entry_href("pos", std::slice::from_ref(&base), None),
            Some(base.href.clone())
        );
        for href in [
            "javascript:alert(1)",
            "http://pos.example/sso",
            "//evil.example/sso",
            "https://user:secret@pos.example/sso",
            "/",
            "",
            "/holdings/acme/pos\nset-cookie: forged",
        ] {
            let choice = ProductEntryChoice {
                href: href.to_owned(),
                ..base.clone()
            };
            assert_eq!(
                direct_product_entry_href("pos", std::slice::from_ref(&choice), None),
                None,
                "{href:?}"
            );
        }
        let wrong_product = ProductEntryChoice {
            product_id: "sales".to_owned(),
            ..base.clone()
        };
        assert_eq!(
            direct_product_entry_href("pos", std::slice::from_ref(&wrong_product), None),
            None
        );
        let bad_slug = ProductEntryChoice {
            holding_slug: "Acme".to_owned(),
            ..base.clone()
        };
        assert_eq!(
            direct_product_entry_href("pos", std::slice::from_ref(&bad_slug), None),
            None
        );
        let signed_out = pair_port(PairRec::new(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
            200,
            "{}",
        ));
        assert_eq!(
            run(signed_out.product_entry_choices()),
            Err(PosError::Unauthorized)
        );
        let forbidden = pair_port(PairRec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
            200,
            "{}",
        ));
        assert_eq!(
            run(forbidden.product_entry_choices()),
            Err(PosError::Forbidden)
        );
        let malformed = seat_port(
            r#"{"data":{"workspaces":[{"kind":"work","productId":"pos","scope":{"kind":"holding","holdingSlug":"acme"}}]}}"#,
            "{}",
        );
        assert!(matches!(
            run(malformed.product_entry_choices()).expect_err("malformed row"),
            PosError::Unavailable(_)
        ));
        let empty = seat_port(r#"{"data":{"workspaces":[]}}"#, "{}");
        assert_eq!(run(empty.product_entry_choices()).expect("empty"), Vec::new());
        let bare = BarePort;
        assert!(matches!(
            run(bare.product_entry_choices()),
            Err(PosError::Unavailable(_))
        ));
    }

}

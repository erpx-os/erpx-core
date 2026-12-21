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
    pub registers: Vec<(String, String, bool)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupPage {
    pub prerequisites: StartupPrereq,
    pub mapping: StartupMapping,
    pub workspace: StartupWorkspace,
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
    fn create_startup<'a>(&'a self, _kind: &'a str, _body: &'a Value) -> Fut<'a, String> {
        Box::pin(async move {
            Err(PosError::Unavailable(
                "Creating a startup reference is not available on this connection.".to_owned(),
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
        }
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
        if let Some(user_id) = &self.context_user {
            out.retain(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-context-user"));
            out.push(("x-erpx-context-user".to_owned(), user_id.clone()));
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
    hash: &str,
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
    if command_id != request.command_id
        || pair_id != request.pair_id
        || payload_hash != hash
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
    if command_id != request.command_id {
        return Err(bad());
    }
    let held = pair_held_of(&root).ok_or_else(bad)?;
    let inbox_sync = pair_inbox_sync_of(&root, &request.command_id).ok_or_else(bad)?;
    let receipt = match root.get("receipt") {
        Some(Value::Null) | None => None,
        Some(row) => Some(room_charge_receipt_of(row, request, &payload_hash).ok_or_else(bad)?),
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

fn split_receipt(body: &str, sale: &str) -> Result<String, PosError> {
    let data = data_of(body)?;
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if valid_uuid(id) && id != sale && data.get("version").is_none() {
        return Ok(id.to_owned());
    }
    Err(PosError::Unavailable("bill split receipt mismatch".to_owned()))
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

fn valid_ctx_key(value: &Option<String>) -> bool {
    value.as_ref().is_none_or(|key| {
        key.chars().count() == 64
            && key
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn req_bool(row: &Value, key: &str) -> Option<bool> {
    row.get(key).and_then(Value::as_bool)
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
    let pre_company = req_text(pre, "companyId").ok_or_else(bad)?;
    let pre_ctx = pre.get("contextKey").and_then(Value::as_str).map(str::to_owned);
    if !valid_ctx_key(&pre_ctx) {
        return Err(bad());
    }
    let prerequisites = StartupPrereq {
        company_id: pre_company.clone(),
        available: req_bool(pre, "available").ok_or_else(bad)?,
        configured: pre.get("configured").and_then(Value::as_bool),
        context_key: pre_ctx,
        can_create_chart: req_bool(pre, "canCreateChart").unwrap_or(false),
        can_create_account: req_bool(pre, "canCreateAccount").unwrap_or(false),
        can_create_period: req_bool(pre, "canCreatePeriod").unwrap_or(false),
        can_confirm_rate: req_bool(pre, "canConfirmRate").unwrap_or(false),
        unsupported_existing_mapping: req_bool(pre, "unsupportedExistingMapping").unwrap_or(false),
        unavailable_reason: req_text(pre, "unavailableReason").unwrap_or_default(),
        charts: startup_charts_of(pre)?,
        accounts: startup_accounts_of(pre)?,
        periods,
        rates,
    };
    let map_company = req_text(map, "companyId").ok_or_else(bad)?;
    let map_ctx = map.get("contextKey").and_then(Value::as_str).map(str::to_owned);
    if !valid_ctx_key(&map_ctx) {
        return Err(bad());
    }
    let configuration = match map.get("configuration") {
        None | Some(Value::Null) => None,
        Some(raw) => {
            let mut pairs = Vec::new();
            for key in ["chartId", "currency", "receivableAccountId", "payableAccountId", "revenueAccountId", "inventoryAccountId", "clearingAccountId", "cogsAccountId", "inputTaxAccountId", "outputTaxAccountId", "cashAccountId"] {
                pairs.push((key.to_owned(), req_text(raw, key).ok_or_else(bad)?));
            }
            Some(pairs)
        }
    };
    let defaults = match map.get("expectedSalesDefaults") {
        None | Some(Value::Null) => None,
        Some(raw) => Some((
            req_text(raw, "id").ok_or_else(bad)?,
            raw.get("version").and_then(Value::as_i64).ok_or_else(bad)?,
        )),
    };
    let mapping = StartupMapping {
        company_id: map_company.clone(),
        available: req_bool(map, "available").ok_or_else(bad)?,
        configured: map.get("configured").and_then(Value::as_bool),
        version: map.get("version").and_then(Value::as_i64),
        can_configure: req_bool(map, "canConfigure").unwrap_or(false),
        context_key: map_ctx,
        configuration,
        charts: startup_charts_of(map)?,
        accounts: startup_accounts_of(map)?,
        expected_sales_defaults: defaults,
        requires_approved_defaults: req_bool(map, "requiresApprovedDefaults").unwrap_or(false),
        unsupported_existing_mapping: req_bool(map, "unsupportedExistingMapping").unwrap_or(false),
        unavailable_reason: req_text(map, "unavailableReason").unwrap_or_default(),
    };
    let work_company = req_text(work, "companyId").ok_or_else(bad)?;
    let work_ctx = work.get("contextKey").and_then(Value::as_str).map(str::to_owned);
    if !valid_ctx_key(&work_ctx) {
        return Err(bad());
    }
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
        ));
    }
    let workspace = StartupWorkspace {
        company_id: work_company,
        available: req_bool(work, "available").ok_or_else(bad)?,
        context_key: work_ctx,
        document_currency: req_text(work, "documentCurrency"),
        can_create_warehouse: req_bool(work, "canCreateWarehouse").unwrap_or(false),
        can_create_product: req_bool(work, "canCreateProduct").unwrap_or(false),
        can_prepare_initial_stock: req_bool(work, "canPrepareInitialStock").unwrap_or(false),
        can_bootstrap: req_bool(work, "canBootstrap").unwrap_or(false),
        can_configure_catalogue: req_bool(work, "canConfigureCatalogue").unwrap_or(false),
        can_approve_accounting: req_bool(work, "canApproveAccounting").unwrap_or(false),
        accounting_prepared: req_bool(work, "accountingPrepared").unwrap_or(false),
        accounting_approved: req_bool(work, "accountingApproved").unwrap_or(false),
        unavailable_reason: req_text(work, "unavailableReason").unwrap_or_default(),
        bank_accounts: pair_rows("bankAccounts", work)?,
        branches: pair_rows("branches", work)?,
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
    let company_id = req_text(&data, "companyId").ok_or_else(bad)?;
    let context_key = data.get("contextKey").and_then(Value::as_str).map(str::to_owned);
    if !valid_ctx_key(&context_key) {
        return Err(bad());
    }
    let selection = data.get("selection").ok_or_else(bad)?;
    let readiness = data.get("readiness").ok_or_else(bad)?;
    let mut warehouses = Vec::new();
    for row in rows_of(data.get("warehouses"), "warehouses")? {
        warehouses.push(InitialWarehouse {
            id: req_text(row, "id").ok_or_else(bad)?,
            name: req_text(row, "name").ok_or_else(bad)?,
            branch_id: req_text(row, "branchId").unwrap_or_default(),
        });
    }
    let mut branches = Vec::new();
    for row in rows_of(data.get("branches"), "branches")? {
        branches.push((req_text(row, "id").ok_or_else(bad)?, req_text(row, "name").ok_or_else(bad)?));
    }
    let mut products = Vec::new();
    for row in rows_of(data.get("products"), "products")? {
        products.push(InitialProduct {
            id: req_text(row, "id").ok_or_else(bad)?,
            sku: req_text(row, "sku").ok_or_else(bad)?,
            name: req_text(row, "name").ok_or_else(bad)?,
            unit: req_text(row, "unit").unwrap_or_default(),
            tracking_mode: req_text(row, "trackingMode").unwrap_or_default(),
        });
    }
    let record = match data.get("record") {
        None | Some(Value::Null) => None,
        Some(raw) => {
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
                journal_id: req_text(raw, "journalId").unwrap_or_default(),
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
    Ok(InitialPage {
        company_id,
        available: req_bool(&data, "available").ok_or_else(bad)?,
        currency: req_text(&data, "currency").unwrap_or_default(),
        context_key,
        unavailable_reason: req_text(&data, "unavailableReason").unwrap_or_default(),
        can_prepare: req_bool(&data, "canPrepare").unwrap_or(false),
        sel_warehouse: req_text(selection, "warehouseId").unwrap_or_default(),
        sel_product: req_text(selection, "productId").unwrap_or_default(),
        sel_date: req_text(selection, "countDate").unwrap_or_default(),
        readiness_posting: req_bool(readiness, "postingConfigured").unwrap_or(false),
        readiness_variance: req_bool(readiness, "varianceAccountAvailable").unwrap_or(false),
        readiness_period: req_bool(readiness, "postingPeriodAvailable").unwrap_or(false),
        warehouses,
        branches,
        products,
        record,
    })
}

fn room_rows_of(body: &str) -> Result<Vec<RoomChargeReview>, PosError> {
    let data = data_of(body)?;
    let rows = data.as_array().ok_or_else(|| PosError::Unavailable("malformed room-charge queue".to_owned()))?;
    let bad = || PosError::Unavailable("malformed room-charge review".to_owned());
    let mut out = Vec::new();
    for row in rows {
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
            property_id: req_text(row, "property_id").ok_or_else(bad)?,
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
        room_charge: !matches!(raw.get("roomCharge"), None | Some(Value::Null)),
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
            let reply = self.post_cmd("payment.create", &body, &key)?;
            payment_receipt(&reply.body, sale, version)?;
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
            startup_page_of(&reply.body)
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
            initial_page_of(&reply.body)
        })
    }

    fn get_initial_record<'a>(&'a self, id: &'a str) -> Fut<'a, InitialPage> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PosError::Invalid("count id is required".into()));
            }
            let reply = self.get_initial_reply(&format!("/{}", escape(id)))?;
            let page = initial_page_of(&reply.body)?;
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
            if attachments.len() > 10 || attachments.iter().any(|value| value.is_empty()) {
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
            room_rows_of(&reply.body)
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
        Box::pin(async move {
            if !room_charge_submit_ok(request) {
                return Err(PosError::Invalid(
                    "Review the room charge and try again.".into(),
                ));
            }
            if !pair_scope_ok(&self.send_headers()) {
                return Err(PosError::Invalid(
                    "Select an authorized POS branch workspace.".into(),
                ));
            }
            let body = serde_json::json!({
                "command_id": request.command_id,
                "pair_id": request.pair_id,
                "amount_minor": request.amount_minor,
                "property_id": request.property_id,
                "stay_id": request.stay_id,
                "account_id": request.account_id,
            });
            let reply = self.post_pair_submit(&body.to_string(), &request.command_id)?;
            room_charge_submit_of(&reply.body, request)
        })
    }

    fn pair_status<'a>(&'a self, pair_id: &'a str, command_id: &'a str) -> Fut<'a, PairStatus> {
        Box::pin(async move {
            if !pair_text(pair_id) || !pair_text(command_id) {
                return Err(PosError::Invalid(
                    "Review the room charge and try again.".into(),
                ));
            }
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
        })
    }

    fn get_receipt<'a>(&'a self, sale: &'a str) -> Fut<'a, Option<ReceiptSnapshot>> {
        Box::pin(async move {
            if sale.is_empty() {
                return Err(PosError::Invalid("sale id is required".into()));
            }
            let reply = self.get_front(&format!("?sale={}", escape(sale)))?;
            let data = data_of(&reply.body)?;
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

    fn list_pending_transfers<'a>(&'a self) -> Fut<'a, PendingPage> {
        Box::pin(async move {
            let reply = self.get_front("")?;
            let data = data_of(&reply.body)?;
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
            let reply = self.post_cmd("payment.verify_transfer", &body, &key)?;
            let data = data_of(&reply.body)?;
            if data.get("id").and_then(Value::as_str) == Some(payment)
                && data.get("state").and_then(Value::as_str) == Some("succeeded")
                && data.get("bankTransactionId").and_then(Value::as_str) == Some(bank)
            {
                Ok(())
            } else {
                Err(PosError::Unavailable("transfer verification receipt mismatch".to_owned()))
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
            let reply = self.post_cmd("payment.cancel_transfer", &body, &key)?;
            let data = data_of(&reply.body)?;
            if data.get("id").and_then(Value::as_str) == Some(payment) {
                Ok(())
            } else {
                Err(PosError::Unavailable("transfer cancellation receipt mismatch".to_owned()))
            }
        })
    }

    fn get_package<'a>(&'a self) -> Fut<'a, Option<PackageNotice>> {
        Box::pin(async move {
            let reply = self.get_front("")?;
            let data = data_of(&reply.body)?;
            Ok(package_of(&data))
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
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            PairRec::new(200, "", 200, "{}"),
        )
        .with_context(erpx_client::Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
        .with_context_user("");
        let sent = port.send_headers();
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("stale-user"));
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
        assert!(port.transport.gets().is_empty());
    }

    #[test]
    fn submit_awaiting_posts_once_without_status_call() {
        let body = format!(
            r#"{{"command_id":"cmd-1","status":"awaiting_outcome","payload_hash":"{}","receipt":null}}"#,
            pair_hash()
        );
        let port = pair_port(PairRec::new(200, "", 200, &body));
        let reply = run(port.submit_room_charge(&room_submit())).expect("awaiting reply");
        assert_eq!(reply.status, PairCommandStatus::AwaitingOutcome);
        assert!(!reply.terminal());
        assert_eq!(reply.receipt, None);
        assert_eq!(port.transport.posts().len(), 1);
        assert!(port.transport.gets().is_empty());
    }

    #[test]
    fn submit_transport_failure_posts_once() {
        let mut rec = PairRec::new(200, "", 200, &submit_ok_body());
        rec.fail_post = true;
        let port = pair_port(rec);
        let failed = run(port.submit_room_charge(&room_submit()));
        assert!(matches!(failed, Err(PosError::Unavailable(_))));
        assert_eq!(port.transport.posts().len(), 1);
        assert!(port.transport.gets().is_empty());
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
        let port = seat_port("", r#"{"data":{"id":"pay-1","saleId":"sale-1","version":4}}"#);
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

    #[test]
    fn http_startup_parses_views_and_rejects_company_mismatch() {
        let key = "a".repeat(64);
        let body = format!(
            r#"{{"data":{{"prerequisites":{{"companyId":"co-1","available":true,"configured":false,"contextKey":"{key}","canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":false,"canConfirmRate":false,"unsupportedExistingMapping":false,"unavailableReason":null,"charts":[{{"id":"chart-1","name":"Main","baseCurrency":"THB"}}],"accounts":[{{"id":"acc-1","chartId":"chart-1","code":"1000","name":"Cash","category":"asset","currency":"THB","controlKind":"bank"}}],"periods":[],"rates":[]}},"mapping":{{"companyId":"co-1","available":true,"configured":false,"version":0,"canConfigure":true,"contextKey":"{key}","configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unsupportedExistingMapping":false,"unavailableReason":null}},"workspace":{{"companyId":"co-1","available":true,"contextKey":"{key}","documentCurrency":"THB","canCreateWarehouse":true,"canCreateProduct":true,"canPrepareInitialStock":false,"canBootstrap":false,"canConfigureCatalogue":false,"canApproveAccounting":false,"accountingPrepared":false,"accountingApproved":false,"unavailableReason":null,"bankAccounts":[],"branches":[{{"id":"br-1","name":"HQ"}}],"warehouses":[],"products":[],"registers":[]}}}}}}"#
        );
        let port = seat_port(&body, "{}");
        let page = run(port.get_startup()).expect("startup parses");
        assert_eq!(page.prerequisites.charts.len(), 1);
        assert_eq!(page.prerequisites.accounts[0].code, "1000");
        assert_eq!(page.mapping.context_key.as_deref(), Some(key.as_str()));
        assert_eq!(page.workspace.branches[0].1, "HQ");
        let wrong = body.replace("\"companyId\":\"co-1\",\"available\":true,\"contextKey\"", "\"companyId\":\"co-9\",\"available\":true,\"contextKey\"");
        let refused = seat_port(&wrong, "{}");
        assert!(matches!(run(refused.get_startup()), Err(PosError::Unavailable(_))));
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
}

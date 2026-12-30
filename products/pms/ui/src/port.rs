use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use erpx_client::legal_wire::scoped_headers;
use erpx_client::wire::{
    data_envelope, error_code, error_message, escape, public_headers, valid_command_key,
};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse, WorkContext, slug};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub id: String,
    pub number: String,
    pub type_id: String,
    pub building: String,
    pub floor: String,
    pub cleanliness: String,
    pub active: bool,
    pub dnd: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stay {
    pub id: String,
    pub state: String,
    pub guest_id: String,
    pub reservation_id: String,
    pub room_id: String,
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub total_minor: i64,
    pub currency: String,
    pub permissions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folio {
    pub account_id: String,
    pub state: String,
    pub due_minor: Option<i64>,
    pub advance_minor: Option<i64>,
    pub deposit_minor: Option<i64>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomPage {
    pub items: Vec<Room>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StayPage {
    pub items: Vec<Stay>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub room_id: String,
    pub kind: String,
    pub date: String,
    pub state: String,
    pub priority: String,
    pub assignee_id: String,
    pub checklist: Vec<String>,
    pub checked: Vec<String>,
    pub notes: String,
    pub completed_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaintenanceBlock {
    pub id: String,
    pub name: String,
    pub room_id: String,
    pub type_id: String,
    pub from: String,
    pub to: String,
    pub release_date: String,
    pub quantity: i64,
    pub kind: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HousekeepingPage {
    pub items: Vec<Task>,
    pub next_cursor: Option<String>,
    pub rooms: Vec<Room>,
    pub blocks: Vec<MaintenanceBlock>,
    pub staff: Vec<StaffOption>,
    pub permissions: Vec<String>,
    pub user_id: String,
    pub business_date: String,
    pub property_state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Night {
    pub id: String,
    pub date: String,
    pub state: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayControls {
    pub business_date: String,
    pub open_bills: i64,
    pub pending_payments: i64,
    pub open_shifts: i64,
    pub direct_sales_minor: i64,
    pub room_charges_minor: i64,
    pub cash_received_minor: i64,
    pub verified_transfer_minor: i64,
    pub stock_value_minor: i64,
    pub stock_ledger_minor: i64,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NightAuditPage {
    pub items: Vec<Night>,
    pub next_cursor: Option<String>,
    pub business_date: String,
    pub property_state: String,
    pub currency: String,
    pub permissions: Vec<String>,
    pub day_controls: Option<DayControls>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shift {
    pub id: String,
    pub name: String,
    pub user_id: String,
    pub date: String,
    pub state: String,
    pub opening_minor: i64,
    pub cash_minor: i64,
    pub counted_minor: i64,
    pub variance_minor: i64,
    pub handover: String,
    pub reviewed_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashierPage {
    pub items: Vec<Shift>,
    pub next_cursor: Option<String>,
    pub permissions: Vec<String>,
    pub user_id: String,
    pub business_date: String,
    pub property_state: String,
    pub currency: String,
    pub staff: Vec<StaffOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    pub id: String,
    pub party_id: String,
    pub limit_minor: i64,
    pub terms: i64,
    pub state: String,
    pub requested_by: String,
    pub approved_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreditPage {
    pub items: Vec<Credit>,
    pub parties: Vec<PartyOption>,
    pub permissions: Vec<String>,
    pub user_id: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestAccount {
    pub id: String,
    pub name: String,
    pub guest_id: String,
    pub reservation_id: String,
    pub state: String,
    pub due_minor: Option<i64>,
    pub advance_minor: Option<i64>,
    pub deposit_minor: Option<i64>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub account_id: String,
    pub date: String,
    pub description: String,
    pub kind: String,
    pub reference: String,
    pub total_minor: i64,
    pub net_minor: i64,
    pub service_minor: i64,
    pub tax_minor: i64,
    pub method: String,
    pub original_id: String,
    pub source_key: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestAccountPage {
    pub items: Vec<GuestAccount>,
    pub next_cursor: Option<String>,
    pub permissions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestAccountDetail {
    pub account: GuestAccount,
    pub entries: Vec<Entry>,
}

pub const HOTEL_METRICS: [&str; 4] = ["occupancy", "adr", "revpar", "room_revenue"];

#[derive(Clone, Debug, PartialEq)]
pub struct HotelOverview {
    pub id: String,
    pub name: String,
    pub branch_id: String,
    pub business_date: String,
    pub state: String,
    pub capacity: i64,
    pub sold: i64,
    pub inspected: i64,
    pub room_count: i64,
    pub arrivals: i64,
    pub departures: i64,
    pub currency: String,
    pub occupancy: Option<f64>,
    pub room_revenue: Option<i64>,
    pub adr: Option<f64>,
    pub revpar: Option<f64>,
    pub receivable: Option<i64>,
    pub advance: Option<i64>,
    pub deposit: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HotelSourceRow {
    pub id: String,
    pub kind: String,
    pub version: i64,
    pub data: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HotelSourcesPage {
    pub hotel: HotelOverview,
    pub metric: String,
    pub rows: Vec<HotelSourceRow>,
    pub page: i64,
    pub has_next: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refund {
    pub id: String,
    pub guest_account_id: String,
    pub amount_minor: i64,
    pub pocket: String,
    pub reason: String,
    pub state: String,
    pub requested_by: String,
    pub approved_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterRefund {
    pub id: String,
    pub property_id: String,
    pub guest_account_id: String,
    pub amount_minor: i64,
    pub refund_amount_minor: Option<i64>,
    pub refund_state: String,
    pub last_error: Option<String>,
    pub refund_reason: Option<String>,
    pub payer_email: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChargeCorrection {
    pub id: String,
    pub entry_id: String,
    pub guest_account_id: String,
    pub status: String,
    pub version: i64,
    pub reason: String,
    pub requested_by: String,
    pub entry_kind: String,
    pub entry_description: String,
    pub entry_total_minor: i64,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChargeCorrectionPage {
    pub items: Vec<ChargeCorrection>,
    pub permissions: Vec<String>,
    pub user_id: String,
    pub property_state: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferRequest {
    pub id: String,
    pub guest_account_id: String,
    pub shift_id: String,
    pub kind: String,
    pub business_date: String,
    pub currency: String,
    pub amount_minor: i64,
    pub reference: String,
    pub state: String,
    pub version: i64,
    pub recorded_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankEvidence {
    pub id: String,
    pub transaction_date: String,
    pub external_id: String,
    pub amount_minor: i64,
    pub currency: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferPage {
    pub items: Vec<TransferRequest>,
    pub bank_evidence: Vec<BankEvidence>,
    pub permissions: Vec<String>,
    pub user_id: String,
    pub business_date: String,
    pub property_state: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceRequest {
    pub id: String,
    pub text: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guest {
    pub id: String,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub nationality: String,
    pub document_ref: String,
    pub notes: String,
    pub preferred_language: String,
    pub room_preference: String,
    pub requests: Vec<ServiceRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestPage {
    pub items: Vec<Guest>,
    pub next_cursor: Option<String>,
    pub permissions: Vec<String>,
    pub property_state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub id: String,
    pub number: String,
    pub guest_id: String,
    pub guest_name: String,
    pub source: String,
    pub state: String,
    pub external_ref: String,
    pub group_name: String,
    pub campaign_code: String,
    pub notes: String,
    pub has_booking_policy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomTypeOption {
    pub id: String,
    pub name: String,
    pub capacity: i64,
}

pub const RATE_MARKETS: [&str; 3] = ["public", "company", "agent"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RateOption {
    pub id: String,
    pub name: String,
    pub type_id: String,
    pub active: bool,
}

pub fn rates_for_type(rates: &[RateOption], type_id: &str) -> Vec<RateOption> {
    rates
        .iter()
        .filter(|rate| rate.active && (type_id.is_empty() || rate.type_id == type_id))
        .cloned()
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReservationPage {
    pub items: Vec<Reservation>,
    pub next_cursor: Option<String>,
    pub stays: Vec<Stay>,
    pub guests: Vec<GuestOption>,
    pub room_types: Vec<RoomTypeOption>,
    pub rates: Vec<RateOption>,
    pub blocks: Vec<MaintenanceBlock>,
    pub permissions: Vec<String>,
    pub business_date: String,
    pub property_state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReservationDetail {
    pub reservation: Reservation,
    pub stays: Vec<Stay>,
    pub rooms: Vec<Room>,
    pub permissions: Vec<String>,
    pub property_id: String,
    pub property_version: i64,
    pub reservation_version: Option<i64>,
    pub business_date: String,
    pub room_types: Vec<RoomTypeOption>,
    pub rates: Vec<RateOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodayView {
    pub business_date: String,
    pub property_state: String,
    pub currency: String,
    pub permissions: Vec<String>,
    pub rooms: Vec<Room>,
    pub stays: Vec<Stay>,
    pub tasks: Vec<Task>,
    pub accounts: Vec<GuestAccount>,
    pub guests: Vec<GuestOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub product_id: String,
    pub warehouse_id: String,
    pub price_minor: i64,
    pub clean: i64,
    pub issued: i64,
    pub laundry: i64,
    pub lost_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Movement {
    pub id: String,
    pub item_id: String,
    pub room_id: String,
    pub kind: String,
    pub quantity: i64,
    pub reason: String,
    pub date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostItem {
    pub id: String,
    pub description: String,
    pub room_id: String,
    pub guest_id: String,
    pub location: String,
    pub notes: String,
    pub found_date: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryPage {
    pub items: Vec<Item>,
    pub next_cursor: Option<String>,
    pub movements: Vec<Movement>,
    pub lost_items: Vec<LostItem>,
    pub rooms: Vec<Room>,
    pub accounts: Vec<GuestAccount>,
    pub guests: Vec<GuestOption>,
    pub permissions: Vec<String>,
    pub business_date: String,
    pub property_state: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReportTotals {
    pub capacity: i64,
    pub sold: i64,
    pub room_revenue: i64,
    pub net_revenue: i64,
    pub tax: i64,
    pub refunds: i64,
    pub cancellations: i64,
    pub no_shows: i64,
    pub occupancy: f64,
    pub adr: i64,
    pub revpar: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportDay {
    pub date: String,
    pub capacity: i64,
    pub sold: i64,
    pub room_revenue: i64,
    pub net_revenue: i64,
    pub tax: i64,
    pub refunds: i64,
    pub cancellations: i64,
    pub no_shows: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportFlow {
    pub arrivals: i64,
    pub departures: i64,
    pub in_house: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportBalances {
    pub source: String,
    pub due: i64,
    pub advance: i64,
    pub deposit: i64,
    pub total_accounts: i64,
    pub open_accounts: i64,
    pub credit_accounts: i64,
    pub accounts_with_due: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceBalances {
    pub receivable: i64,
    pub advance: i64,
    pub deposit: i64,
    pub refund_payable: i64,
    pub unallocated: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PacePoint {
    pub as_of: String,
    pub coverage_since: Option<String>,
    pub covered: bool,
    pub reservations: i64,
    pub room_nights: i64,
    pub quoted_total: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PacePickup {
    pub reservations: i64,
    pub room_nights: i64,
    pub quoted_total: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportPace {
    pub current: Option<PacePoint>,
    pub previous: Option<PacePoint>,
    pub net_pickup: Option<PacePickup>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelReport {
    pub source: String,
    pub reservations: i64,
    pub room_nights: i64,
    pub quoted_total: i64,
    pub cancelled: i64,
    pub no_shows: i64,
    pub recent_pickup: i64,
    pub unknown_creation: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NightSummary {
    pub business_date: String,
    pub night_state: Option<String>,
    pub job_state: Option<String>,
    pub ready: bool,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RangeReport {
    pub property_id: String,
    pub property_name: String,
    pub branch_id: String,
    pub property_state: String,
    pub business_date: String,
    pub property_business_date: String,
    pub currency: String,
    pub from: String,
    pub to: String,
    pub days: Vec<ReportDay>,
    pub totals: ReportTotals,
    pub flow: ReportFlow,
    pub balances: ReportBalances,
    pub finance_balances: FinanceBalances,
    pub night_audit: NightSummary,
    pub as_of: String,
    pub pace: ReportPace,
    pub channels: Vec<ChannelReport>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportEntry {
    pub id: String,
    pub account_id: String,
    pub date: String,
    pub description: String,
    pub kind: String,
    pub reference: String,
    pub total_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportEntries {
    pub date: String,
    pub page: u32,
    pub rows: Vec<ReportEntry>,
    pub has_next: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub id: String,
    pub property_id: String,
    pub guest_account_id: String,
    pub kind: String,
    pub finance_id: Option<String>,
    pub snapshot_json: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentSummary {
    pub id: String,
    pub property_id: String,
    pub guest_account_id: String,
    pub kind: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportCounts {
    pub room_types: i64,
    pub rooms: i64,
    pub rates: i64,
    pub guests: i64,
    pub reservations: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportTotals {
    pub due: i64,
    pub advance: i64,
    pub advance_tax: i64,
    pub deposit: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportReportError {
    pub row: String,
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportReport {
    pub errors: Vec<ImportReportError>,
    pub counts: ImportCounts,
    pub totals: ImportTotals,
    pub can_approve: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportBatch {
    pub id: String,
    pub state: String,
    pub version: i64,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub opening_journal_id: Option<String>,
    pub created_at: i64,
    pub report: ImportReport,
}

pub const ACCOUNT_KEYS: [&str; 14] = [
    "cash",
    "bank",
    "edc",
    "receivable",
    "advance",
    "deposit",
    "revenue",
    "service",
    "tax",
    "prepaidTax",
    "inventory",
    "consumption",
    "commission",
    "cashDifference",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertySummary {
    pub id: String,
    pub name: String,
    pub branch_id: String,
    pub state: String,
    pub business_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookingImage {
    pub publication_id: String,
    pub alt: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BookingRoomContent {
    pub type_id: String,
    pub description: String,
    pub images: Vec<BookingImage>,
    pub beds: Option<String>,
    pub size_sqm: Option<f64>,
    pub amenities: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BookingSettings {
    pub published: bool,
    pub description: String,
    pub address: String,
    pub contact_email: String,
    pub contact_phone: String,
    pub cancellation_days: i64,
    pub cancellation_time: String,
    pub images: Vec<BookingImage>,
    pub room_content: Vec<BookingRoomContent>,
    pub rate_ids: Vec<String>,
}

impl Default for BookingSettings {
    fn default() -> Self {
        Self {
            published: false,
            description: String::new(),
            address: String::new(),
            contact_email: String::new(),
            contact_phone: String::new(),
            cancellation_days: 1,
            cancellation_time: "18:00".to_owned(),
            images: Vec::new(),
            room_content: Vec::new(),
            rate_ids: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertySettings {
    pub id: String,
    pub branch_id: String,
    pub name: String,
    pub business_date: String,
    pub state: String,
    pub version: i64,
    pub country: String,
    pub currency: String,
    pub timezone: String,
    pub check_in: String,
    pub check_out: String,
    pub cancellation_policy: String,
    pub chart_id: String,
    pub accounts: Vec<(String, String)>,
    pub tax_bps: i64,
    pub service_bps: i64,
    pub tax_inclusive: bool,
    pub advance_tax: bool,
    pub prepared_by: String,
    pub approved_by: Option<String>,
    pub booking_fees_prepared: bool,
    pub booking_fees_prepared_by: String,
    pub online_prepared: bool,
    pub online_prepared_by: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BookingSettingsPage {
    pub booking: BookingSettings,
    pub rate_markets: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookingEmail {
    pub id: String,
    pub reservation_id: String,
    pub state: String,
    pub attempts: i64,
    pub last_error: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookingReadiness {
    pub email: bool,
    pub accounting: bool,
    pub online_accounting: bool,
    pub fees: bool,
    pub connect: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsPage {
    pub properties: Vec<PropertySummary>,
    pub property: Option<PropertySettings>,
    pub room_types: Vec<RoomTypeOption>,
    pub rooms: Vec<Room>,
    pub rates: Vec<RateOption>,
    pub readiness: Vec<String>,
    pub booking_readiness: BookingReadiness,
    pub can_manage_setup: bool,
    pub permissions: Vec<String>,
    pub user_id: String,
    pub default_date: String,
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
pub enum PmsError {
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for PmsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PmsError::Unauthorized => write!(f, "unauthorized"),
            PmsError::Forbidden => write!(f, "forbidden"),
            PmsError::NotFound => write!(f, "not found"),
            PmsError::Conflict(message) => write!(f, "conflict: {message}"),
            PmsError::Unavailable(message) => write!(f, "unavailable: {message}"),
            PmsError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for PmsError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, PmsError>> + Send + 'a>>;

pub(crate) const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

pub fn error_line(error: &PmsError) -> String {
    match error {
        PmsError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        PmsError::Forbidden => "Access denied — Your role cannot do this.".to_owned(),
        PmsError::NotFound => "That record was not found.".to_owned(),
        PmsError::Conflict(message) => message.clone(),
        PmsError::Unavailable(message) => message.clone(),
        PmsError::Invalid(message) => message.clone(),
    }
}

pub const STAY_STATUSES: &[&str] = &[
    "",
    "arrivals",
    "departures",
    "reserved",
    "in_house",
    "checked_out",
    "cancelled",
    "no_show",
    "completed",
];

pub const ROOM_STATUSES: &[&str] = &["", "dirty", "clean", "inspected"];

pub fn parse_day(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year = value.get(0..4)?.parse::<i64>().ok()?;
    let month = value.get(5..7)?.parse::<i64>().ok()?;
    let day = value.get(8..10)?.parse::<i64>().ok()?;
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = (if year >= 0 { year } else { year - 399 }) / 400;
    let year_of_era = year - era * 400;
    let month_prime = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146097 + day_of_era - 719468
}

pub fn valid_range(from: &str, to: &str) -> bool {
    match (parse_day(from), parse_day(to)) {
        (Some(from), Some(to)) => from <= to && to - from <= 93,
        _ => false,
    }
}

pub fn nights_between(arrival: &str, departure: &str) -> Option<i64> {
    let from = parse_day(arrival)?;
    let to = parse_day(departure)?;
    Some(to - from)
}

fn check_range(from: &Option<String>, to: &Option<String>) -> Result<(), PmsError> {
    match (from, to) {
        (None, None) => Ok(()),
        (Some(from), Some(to)) if valid_range(from, to) => Ok(()),
        _ => Err(PmsError::Invalid(
            "choose both dates as a range of at most 93 days, first on or before second"
                .to_owned(),
        )),
    }
}

fn check_len(value: &str, max: usize) -> Result<(), PmsError> {
    if value.chars().count() > max {
        return Err(PmsError::Invalid("filter text is too long".to_owned()));
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StayFilter {
    pub status: String,
    pub q: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

impl StayFilter {
    pub fn new(
        status: String,
        q: String,
        from: Option<String>,
        to: Option<String>,
    ) -> Result<Self, PmsError> {
        if !STAY_STATUSES.contains(&status.as_str()) {
            return Err(PmsError::Invalid("unknown stay status".to_owned()));
        }
        let q = q.trim().to_owned();
        check_len(&q, 200)?;
        check_range(&from, &to)?;
        Ok(Self { status, q, from, to })
    }

    pub fn is_default(&self) -> bool {
        self.status.is_empty()
            && self.q.is_empty()
            && self.from.is_none()
            && self.to.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomFilter {
    pub status: String,
    pub q: String,
    pub building: String,
    pub floor: String,
    pub type_id: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

impl RoomFilter {
    pub fn new(
        status: String,
        q: String,
        building: String,
        floor: String,
        type_id: Option<String>,
        from: Option<String>,
        to: Option<String>,
    ) -> Result<Self, PmsError> {
        if !ROOM_STATUSES.contains(&status.as_str()) {
            return Err(PmsError::Invalid("unknown room status".to_owned()));
        }
        let q = q.trim().to_owned();
        let building = building.trim().to_owned();
        let floor = floor.trim().to_owned();
        let type_id = type_id.filter(|value| !value.is_empty());
        check_len(&q, 200)?;
        check_len(&building, 120)?;
        check_len(&floor, 40)?;
        if let Some(value) = &type_id {
            check_len(value, 200)?;
        }
        check_range(&from, &to)?;
        Ok(Self {
            status,
            q,
            building,
            floor,
            type_id,
            from,
            to,
        })
    }

    pub fn is_default(&self) -> bool {
        self.status.is_empty()
            && self.q.is_empty()
            && self.building.is_empty()
            && self.floor.is_empty()
            && self.type_id.is_none()
            && self.from.is_none()
            && self.to.is_none()
    }
}

pub const RESERVATION_STATUSES: &[&str] = &[
    "",
    "confirmed",
    "payment_pending",
    "cancelled",
    "no_show",
    "completed",
];

pub const ACCOUNT_STATUSES: &[&str] = &["", "open", "closed"];

pub const TASK_KINDS: &[&str] = &["arrival", "stayover", "departure"];

pub const TASK_PRIORITIES: &[&str] = &["normal", "urgent"];

pub const SERVICE_STATES: &[&str] = &["open", "completed", "cancelled"];

pub const ITEM_KINDS: &[&str] = &["minibar", "supply", "linen"];

pub const LOST_RELEASE_STATES: &[&str] = &["returned", "disposed"];

pub const PAYMENT_METHODS: &[&str] = &["cash", "transfer", "edc"];

pub const REFUND_POCKETS: &[&str] = &["advance", "deposit"];

pub const TRANSFER_KINDS: &[&str] = &["receipt", "deposit"];

pub const MAX_QUANTITY: i64 = 100_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReservationFilter {
    pub status: String,
    pub q: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

impl ReservationFilter {
    pub fn new(
        status: String,
        q: String,
        from: Option<String>,
        to: Option<String>,
    ) -> Result<Self, PmsError> {
        if !RESERVATION_STATUSES.contains(&status.as_str()) {
            return Err(PmsError::Invalid("unknown reservation status".to_owned()));
        }
        let q = q.trim().to_owned();
        check_len(&q, 200)?;
        check_range(&from, &to)?;
        Ok(Self { status, q, from, to })
    }

    pub fn is_default(&self) -> bool {
        self.status.is_empty()
            && self.q.is_empty()
            && self.from.is_none()
            && self.to.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountFilter {
    pub status: String,
    pub q: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

impl AccountFilter {
    pub fn new(
        status: String,
        q: String,
        from: Option<String>,
        to: Option<String>,
    ) -> Result<Self, PmsError> {
        if !ACCOUNT_STATUSES.contains(&status.as_str()) {
            return Err(PmsError::Invalid("unknown guest account status".to_owned()));
        }
        let q = q.trim().to_owned();
        check_len(&q, 200)?;
        check_range(&from, &to)?;
        Ok(Self { status, q, from, to })
    }

    pub fn is_default(&self) -> bool {
        self.status.is_empty()
            && self.q.is_empty()
            && self.from.is_none()
            && self.to.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuestFilter {
    pub q: String,
}

impl GuestFilter {
    pub fn new(q: String) -> Result<Self, PmsError> {
        let q = q.trim().to_owned();
        check_len(&q, 200)?;
        Ok(Self { q })
    }

    pub fn is_default(&self) -> bool {
        self.q.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InventoryFilter {
    pub q: String,
}

impl InventoryFilter {
    pub fn new(q: String) -> Result<Self, PmsError> {
        let q = q.trim().to_owned();
        check_len(&q, 200)?;
        Ok(Self { q })
    }

    pub fn is_default(&self) -> bool {
        self.q.is_empty()
    }
}

pub const MAX_REPORT_PAGE: u32 = 10_000;

fn report_property(value: &str) -> Result<String, PmsError> {
    let property_id = value.trim().to_owned();
    if property_id.is_empty()
        || property_id.chars().count() > 200
        || property_id.chars().any(char::is_control)
    {
        return Err(PmsError::Invalid("choose a hotel for the report".to_owned()));
    }
    Ok(property_id)
}

fn valid_document_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportFilter {
    pub property_id: String,
    pub from: String,
    pub to: String,
}

impl ReportFilter {
    pub fn new(property_id: String, from: String, to: String) -> Result<Self, PmsError> {
        let property_id = report_property(&property_id)?;
        let (Some(from_day), Some(to_day)) = (parse_day(&from), parse_day(&to)) else {
            return Err(PmsError::Invalid(
                "choose valid report dates".to_owned(),
            ));
        };
        if from_day > to_day || to_day - from_day >= 93 {
            return Err(PmsError::Invalid(
                "choose a range of at most 93 days, first on or before second".to_owned(),
            ));
        }
        Ok(Self { property_id, from, to })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportEntriesFilter {
    pub property_id: String,
    pub date: String,
    pub page: u32,
}

impl ReportEntriesFilter {
    pub fn new(property_id: String, date: String, page: u32) -> Result<Self, PmsError> {
        let property_id = report_property(&property_id)?;
        if parse_day(&date).is_none() {
            return Err(PmsError::Invalid(
                "choose a valid report date".to_owned(),
            ));
        }
        if !(1..=MAX_REPORT_PAGE).contains(&page) {
            return Err(PmsError::Invalid("choose a valid report page".to_owned()));
        }
        Ok(Self { property_id, date, page })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StayAction {
    CheckIn,
    PreviewCheckout,
    CheckOut { late_fee_minor: i64, reason: String },
    Cancel { reason: String },
    NoShow { reason: String },
    AssignRoom { room_id: String, reason: String },
    MoveRoom { room_id: String, reason: String },
    ChangeGuest { guest_id: String },
    RouteGuestAccount { guest_account_id: String },
    ChangeDates {
        arrival: String,
        departure: String,
        rate_id: String,
        reason: String,
    },
    Upgrade {
        room_id: String,
        rate_id: String,
        reason: String,
    },
}

impl StayAction {
    pub fn operation(&self) -> &'static str {
        match self {
            StayAction::CheckIn => "stay.check_in",
            StayAction::PreviewCheckout => "stay.preview_checkout",
            StayAction::CheckOut { .. } => "stay.check_out",
            StayAction::Cancel { .. } => "stay.cancel",
            StayAction::NoShow { .. } => "stay.no_show",
            StayAction::AssignRoom { .. } => "stay.assign",
            StayAction::MoveRoom { .. } => "stay.move",
            StayAction::ChangeGuest { .. } => "stay.guest",
            StayAction::RouteGuestAccount { .. } => "stay.route_guest_account",
            StayAction::ChangeDates { .. } => "stay.change_dates",
            StayAction::Upgrade { .. } => "stay.upgrade",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StayIntent {
    pub stay_id: String,
    pub action: StayAction,
    pub key: String,
}

pub const MAX_LATE_FEE_MINOR: i64 = 99_999_999_999;

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value.chars().any(char::is_control)
}

fn valid_room_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

pub fn can_check_in(state: &str) -> bool {
    state == "reserved"
}

pub fn can_checkout(state: &str) -> bool {
    state == "in_house"
}

pub fn can_cancel(state: &str) -> bool {
    state == "reserved"
}

pub fn can_no_show(state: &str) -> bool {
    state == "reserved"
}

pub fn can_assign_room(state: &str) -> bool {
    state == "reserved"
}

pub fn can_move_room(state: &str) -> bool {
    state == "in_house"
}

pub fn can_change_guest(state: &str) -> bool {
    state == "reserved" || state == "in_house"
}

pub fn can_route_guest_account(state: &str) -> bool {
    state == "reserved" || state == "in_house"
}

pub fn can_change_dates(state: &str) -> bool {
    state == "reserved" || state == "in_house"
}

pub fn can_upgrade(state: &str) -> bool {
    state == "in_house"
}

pub fn can_frontdesk(permissions: &[String]) -> bool {
    permissions.iter().any(|permission| permission == "pms.frontdesk")
}

pub fn has_perm(permissions: &[String], name: &str) -> bool {
    permissions.iter().any(|permission| permission == name)
}

pub fn can_housekeeping(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.housekeeping")
}

pub fn can_inspect(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.inspect")
}

pub fn can_maintenance(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.maintenance")
}

pub fn can_audit(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.audit")
}

pub fn can_audit_write(permissions: &[String]) -> bool {
    can_audit(permissions) && has_perm(permissions, "pms.read")
}

pub fn can_cashier(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.cashier")
}

pub const CASHIER_RECORD_KINDS: [&str; 4] = [
    "pms_record",
    "pms_entry",
    "pms_hotel_sources",
    "pms_hotel_record",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CashierRecordTarget {
    Stay,
    Entry,
    HotelSources,
    HotelRecord,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CashierRecord {
    Stay(Stay),
    Entry(Entry),
    HotelSources(HotelSourcesPage),
    HotelRecord(HotelSourceRow),
}

pub fn cashier_record_target(
    app: &str,
    kind: &str,
    section: &str,
) -> Result<CashierRecordTarget, PmsError> {
    if app != "pms" || section != "overview" {
        return Err(PmsError::NotFound);
    }
    match kind {
        "pms_record" => Ok(CashierRecordTarget::Stay),
        "pms_entry" => Ok(CashierRecordTarget::Entry),
        "pms_hotel_sources" => Ok(CashierRecordTarget::HotelSources),
        "pms_hotel_record" => Ok(CashierRecordTarget::HotelRecord),
        _ => Err(PmsError::NotFound),
    }
}

pub fn can_cashier_record(permissions: &[String]) -> bool {
    can_cashier(permissions)
}

pub const ROOMS_RECORD_KINDS: [&str; 4] = [
    "pms_record",
    "pms_entry",
    "pms_hotel_sources",
    "pms_hotel_record",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomsRecordRoute {
    Room,
    Entry,
    HotelSources,
    HotelRecord,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RoomsRecord {
    Room(Room),
    Entry(Entry),
    HotelSources(HotelSourcesPage),
    HotelRecord(HotelSourceRow),
}

pub fn rooms_record_route(
    app: &str,
    kind: &str,
    section: &str,
) -> Result<RoomsRecordRoute, PmsError> {
    if app != "pms" || section != "overview" {
        return Err(PmsError::NotFound);
    }
    match kind {
        "pms_record" => Ok(RoomsRecordRoute::Room),
        "pms_entry" => Ok(RoomsRecordRoute::Entry),
        "pms_hotel_sources" => Ok(RoomsRecordRoute::HotelSources),
        "pms_hotel_record" => Ok(RoomsRecordRoute::HotelRecord),
        _ => Err(PmsError::NotFound),
    }
}

pub fn can_rooms_record(
    route: RoomsRecordRoute,
    permissions: &[String],
) -> bool {
    match route {
        RoomsRecordRoute::Room
        | RoomsRecordRoute::Entry
        | RoomsRecordRoute::HotelSources
        | RoomsRecordRoute::HotelRecord => {
            can_housekeeping(permissions) || can_maintenance(permissions)
        }
    }
}

pub const FRONT_DESK_RECORD_KINDS: [&str; 4] = [
    "pms_record",
    "pms_entry",
    "pms_hotel_sources",
    "pms_hotel_record",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontDeskRecordTarget {
    Stay,
    Entry,
    HotelSources,
    HotelRecord,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FrontDeskRecord {
    Stay(Stay),
    Entry(Entry),
    HotelSources(HotelSourcesPage),
    HotelRecord(HotelSourceRow),
}

pub fn front_desk_record_target(
    app: &str,
    kind: &str,
    section: &str,
) -> Result<FrontDeskRecordTarget, PmsError> {
    if app != "pms" || section != "overview" {
        return Err(PmsError::NotFound);
    }
    match kind {
        "pms_record" => Ok(FrontDeskRecordTarget::Stay),
        "pms_entry" => Ok(FrontDeskRecordTarget::Entry),
        "pms_hotel_sources" => Ok(FrontDeskRecordTarget::HotelSources),
        "pms_hotel_record" => Ok(FrontDeskRecordTarget::HotelRecord),
        _ => Err(PmsError::NotFound),
    }
}

pub fn can_front_desk_record(permissions: &[String]) -> bool {
    can_frontdesk(permissions)
}

pub const HOUSEKEEPING_RECORD_KINDS: [&str; 4] = [
    "pms_record",
    "pms_entry",
    "pms_hotel_sources",
    "pms_hotel_record",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HousekeepingRecordRoute {
    Task,
    Entry,
    HotelSources,
    HotelRecord,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HousekeepingRecord {
    Task(Task),
    Entry(Entry),
    HotelSources(HotelSourcesPage),
    HotelRecord(HotelSourceRow),
}

pub fn housekeeping_record_route(
    app: &str,
    kind: &str,
    section: &str,
) -> Result<HousekeepingRecordRoute, PmsError> {
    if app != "pms" || section != "overview" {
        return Err(PmsError::NotFound);
    }
    match kind {
        "pms_record" => Ok(HousekeepingRecordRoute::Task),
        "pms_entry" => Ok(HousekeepingRecordRoute::Entry),
        "pms_hotel_sources" => Ok(HousekeepingRecordRoute::HotelSources),
        "pms_hotel_record" => Ok(HousekeepingRecordRoute::HotelRecord),
        _ => Err(PmsError::NotFound),
    }
}

pub fn can_housekeeping_record(
    route: HousekeepingRecordRoute,
    permissions: &[String],
) -> bool {
    match route {
        HousekeepingRecordRoute::Task
        | HousekeepingRecordRoute::HotelSources
        | HousekeepingRecordRoute::HotelRecord => {
            can_housekeeping(permissions) || can_inspect(permissions)
        }
        HousekeepingRecordRoute::Entry => can_financial(permissions),
    }
}

pub fn can_approve(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.approve")
}

pub fn can_financial(permissions: &[String]) -> bool {
    can_cashier(permissions) || has_perm(permissions, "pms.reports")
}

pub fn can_reservations(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.reservations")
}

pub fn can_guests_view(permissions: &[String]) -> bool {
    can_reservations(permissions) || can_frontdesk(permissions) || can_financial(permissions)
}

pub fn can_guest_save(permissions: &[String], property_state: &str) -> bool {
    can_reservations(permissions) && (property_state == "open" || property_state == "setup")
}

pub fn can_service_request(permissions: &[String], property_state: &str) -> bool {
    can_frontdesk(permissions) && property_state == "open"
}

pub fn can_edit_request(state: &str) -> bool {
    state == "open"
}

pub fn can_task_start(state: &str) -> bool {
    state == "pending"
}

pub fn can_task_complete(state: &str) -> bool {
    state == "pending" || state == "working"
}

pub fn can_task_assign(state: &str) -> bool {
    matches!(state, "pending" | "working" | "clean")
}

pub fn can_task_inspect(state: &str, completed_by: &str, user_id: &str) -> bool {
    state == "clean" && !user_id.is_empty() && completed_by != user_id
}

pub fn can_maintenance_close(kind: &str, state: &str) -> bool {
    kind == "maintenance" && state == "active"
}

pub fn can_night_resume(state: &str) -> bool {
    matches!(state, "pending" | "blocked")
}

pub fn can_reservation_cancel(state: &str, has_booking_policy: bool) -> bool {
    state == "confirmed" && !has_booking_policy
}

pub fn can_reservation_no_show(state: &str) -> bool {
    state == "confirmed"
}

pub fn can_block(permissions: &[String], property_state: &str) -> bool {
    can_reservations(permissions) && property_state == "open"
}

pub fn can_charge_add(state: &str) -> bool {
    state == "open" || state == "credit"
}

pub fn can_adjustment(state: &str) -> bool {
    state == "open" || state == "credit"
}

pub fn can_payment(permissions: &[String], state: &str) -> bool {
    can_cashier(permissions) && can_charge_add(state)
}

pub fn can_apply_deposit(account: &GuestAccount, amount_minor: i64) -> bool {
    let (Some(deposit), Some(due)) = (account.deposit_minor, account.due_minor) else {
        return false;
    };
    amount_minor > 0 && amount_minor <= deposit && amount_minor <= due
}

pub fn can_refund_request(account: &GuestAccount, pocket: &str, amount_minor: i64) -> bool {
    let balance = match pocket {
        "advance" => account.advance_minor,
        "deposit" => account.deposit_minor,
        _ => None,
    };
    match balance {
        Some(balance) => amount_minor > 0 && amount_minor <= balance,
        None => false,
    }
}

pub fn can_refund_decide(refund: &Refund, permissions: &[String], user_id: &str) -> bool {
    can_approve(permissions)
        && refund.state == "requested"
        && !user_id.is_empty()
        && refund.requested_by != user_id
}

pub fn can_refund_pay(
    refund: &Refund,
    account: &GuestAccount,
    permissions: &[String],
    method: &str,
    shift: Option<&Shift>,
) -> bool {
    let Some(shift) = shift else {
        return false;
    };
    let balance = match refund.pocket.as_str() {
        "advance" => account.advance_minor,
        "deposit" => account.deposit_minor,
        _ => None,
    };
    can_cashier(permissions)
        && refund.state == "approved"
        && refund.guest_account_id == account.id
        && can_charge_add(&account.state)
        && PAYMENT_METHODS.contains(&method)
        && balance.is_some_and(|balance| refund.amount_minor > 0 && refund.amount_minor <= balance)
        && (method != "cash" || shift.cash_minor >= refund.amount_minor)
}

pub fn can_account_create(permissions: &[String]) -> bool {
    can_cashier(permissions)
}

pub fn can_account_rename(account: &GuestAccount) -> bool {
    can_charge_add(&account.state)
}

pub fn can_account_close(account: &GuestAccount) -> bool {
    let (Some(due), Some(advance), Some(deposit)) =
        (account.due_minor, account.advance_minor, account.deposit_minor)
    else {
        return false;
    };
    can_charge_add(&account.state)
        && advance == 0
        && deposit == 0
        && (due == 0 || account.state == "credit")
}

pub fn can_account_merge(from: &GuestAccount, to: &GuestAccount) -> bool {
    from.id != to.id
        && can_charge_add(&from.state)
        && can_charge_add(&to.state)
        && from.reservation_id == to.reservation_id
}

pub fn can_entry_transfer(account: &GuestAccount, entry: &Entry, to: &GuestAccount) -> bool {
    let Some(due) = account.due_minor else {
        return false;
    };
    account.id == entry.account_id
        && (entry.kind == "charge" || entry.kind == "transfer")
        && entry.total_minor > 0
        && due >= entry.total_minor
        && can_charge_add(&account.state)
        && can_charge_add(&to.state)
        && to.id != account.id
}

pub fn pos_sourced(entry: &Entry) -> bool {
    entry.source_key == "pos" || entry.source_key.starts_with("pos:")
}

pub fn can_correction_request(
    permissions: &[String],
    property_state: &str,
    account: &GuestAccount,
    entry: &Entry,
    corrections: &[ChargeCorrection],
) -> bool {
    can_cashier(permissions)
        && property_state == "open"
        && can_charge_add(&account.state)
        && entry.account_id == account.id
        && (entry.kind == "charge" || entry.kind == "transfer")
        && entry.total_minor > 0
        && !pos_sourced(entry)
        && !corrections
            .iter()
            .any(|correction| correction.entry_id == entry.id && correction.status == "pending")
}

pub fn can_correction_review(
    correction: &ChargeCorrection,
    permissions: &[String],
    property_state: &str,
    user_id: &str,
) -> bool {
    can_approve(permissions)
        && property_state == "open"
        && correction.status == "pending"
        && correction.version >= 1
        && !user_id.trim().is_empty()
        && correction.requested_by != user_id
}

pub fn can_transfer_request(
    permissions: &[String],
    property_state: &str,
    account: &GuestAccount,
    shift: Option<&Shift>,
) -> bool {
    can_cashier(permissions)
        && property_state == "open"
        && can_charge_add(&account.state)
        && shift.is_some_and(|shift| shift.state == "open")
}

pub fn can_transfer_cancel(
    transfer: &TransferRequest,
    permissions: &[String],
    user_id: &str,
) -> bool {
    can_cashier(permissions)
        && transfer.state == "pending"
        && transfer.version >= 1
        && !user_id.trim().is_empty()
        && (transfer.recorded_by == user_id || can_approve(permissions))
}

pub fn can_transfer_verify(
    transfer: &TransferRequest,
    permissions: &[String],
    property_state: &str,
    business_date: &str,
    user_id: &str,
) -> bool {
    has_perm(permissions, "finance.approve")
        && property_state == "open"
        && transfer.state == "pending"
        && transfer.version >= 1
        && transfer.business_date == business_date
        && !user_id.trim().is_empty()
        && transfer.recorded_by != user_id
}

pub fn can_ota_settle(
    permissions: &[String],
    property_state: &str,
    account: &GuestAccount,
    shift: Option<&Shift>,
) -> bool {
    can_cashier(permissions)
        && property_state == "open"
        && account.state == "credit"
        && account.due_minor.is_some_and(|due| due > 0)
        && shift.is_some_and(|shift| shift.state == "open")
}

pub fn can_shift_close(state: &str) -> bool {
    state == "open"
}

pub fn can_shift_review(state: &str, user_id: &str, current_user_id: &str) -> bool {
    state == "closed" && !current_user_id.is_empty() && user_id != current_user_id
}

pub fn can_shift_operate(shift: &Shift, user_id: &str, business_date: &str) -> bool {
    !user_id.is_empty()
        && shift.state == "open"
        && shift.user_id == user_id
        && shift.date == business_date
}

pub const MAX_CREDIT_LIMIT_MINOR: i64 = 99_999_999_999;

pub const MAX_ADJUSTMENT_MINOR: i64 = 99_999_999_999;

pub fn can_credit_request(permissions: &[String]) -> bool {
    can_cashier(permissions)
}

pub fn can_credit_decide(credit: &Credit, permissions: &[String], user_id: &str) -> bool {
    can_approve(permissions)
        && credit.state == "requested"
        && !user_id.is_empty()
        && credit.requested_by != user_id
}

pub fn can_credit_apply(account: &GuestAccount, credit: &Credit) -> bool {
    can_charge_add(&account.state) && credit.state == "approved"
}

pub fn can_configure(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.configure")
}

pub fn can_item_save(permissions: &[String], property_state: &str) -> bool {
    can_configure(permissions) && (property_state == "open" || property_state == "setup")
}

pub fn can_room_save(permissions: &[String], property_state: &str) -> bool {
    can_configure(permissions) && (property_state == "open" || property_state == "setup")
}

pub fn can_room_type_save(permissions: &[String], property_state: &str) -> bool {
    can_configure(permissions) && (property_state == "open" || property_state == "setup")
}

pub fn can_rate_save(permissions: &[String], property_state: &str) -> bool {
    can_configure(permissions) && (property_state == "open" || property_state == "setup")
}

pub fn can_rate_calendar(permissions: &[String], property_state: &str) -> bool {
    can_configure(permissions) && property_state == "open"
}

pub fn can_room_dnd(permissions: &[String], property_state: &str) -> bool {
    can_housekeeping(permissions) && property_state == "open"
}

pub fn can_room_observe(permissions: &[String], property_state: &str) -> bool {
    can_housekeeping(permissions) && property_state == "open"
}

pub fn can_minibar_charge(permissions: &[String], property_state: &str) -> bool {
    can_cashier(permissions) && property_state == "open"
}

pub fn can_stock_move(permissions: &[String], property_state: &str) -> bool {
    can_housekeeping(permissions) && property_state == "open"
}

pub fn can_lost_save(permissions: &[String], property_state: &str) -> bool {
    can_housekeeping(permissions) && (property_state == "open" || property_state == "setup")
}

pub fn can_lost_release(permissions: &[String], property_state: &str, state: &str) -> bool {
    can_stock_move(permissions, property_state) && state == "stored"
}

pub fn can_reports(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.read") && has_perm(permissions, "pms.reports")
}

pub fn can_document_view(permissions: &[String]) -> bool {
    can_financial(permissions)
}

pub fn can_property_create(permissions: &[String]) -> bool {
    can_configure(permissions)
}

pub fn can_property_save(permissions: &[String], property_state: &str) -> bool {
    can_configure(permissions) && (property_state == "open" || property_state == "setup")
}

pub fn can_property_enable(permissions: &[String], property_state: &str) -> bool {
    can_configure(permissions) && property_state == "setup"
}

pub fn can_booking_save(permissions: &[String], property_state: &str) -> bool {
    can_configure(permissions) && (property_state == "open" || property_state == "setup")
}

pub fn can_booking_retry_email(
    permissions: &[String],
    property_state: &str,
    email_state: &str,
) -> bool {
    can_configure(permissions) && property_state == "open" && email_state == "failed"
}

pub fn can_accounting_prepare(permissions: &[String], property_state: &str) -> bool {
    has_perm(permissions, "pms.accounting.prepare")
        && (property_state == "open" || property_state == "setup")
}

pub fn can_accounting_approve(
    permissions: &[String],
    property_state: &str,
    prepared_by: &str,
    user_id: &str,
) -> bool {
    has_perm(permissions, "pms.accounting.approve")
        && (property_state == "open" || property_state == "setup")
        && !prepared_by.trim().is_empty()
        && !user_id.trim().is_empty()
        && prepared_by != user_id
}

pub fn can_booking_fees_prepare(permissions: &[String], property_state: &str) -> bool {
    can_accounting_prepare(permissions, property_state)
}

pub fn can_booking_fees_approve(
    permissions: &[String],
    property_state: &str,
    prepared: bool,
    prepared_by: &str,
    user_id: &str,
) -> bool {
    has_perm(permissions, "pms.accounting.approve")
        && (property_state == "open" || property_state == "setup")
        && prepared
        && !user_id.trim().is_empty()
        && (prepared_by.trim().is_empty() || prepared_by != user_id)
}

pub fn can_online_accounting_prepare(permissions: &[String], property_state: &str) -> bool {
    can_accounting_prepare(permissions, property_state)
}

pub fn can_online_accounting_approve(
    permissions: &[String],
    property_state: &str,
    prepared: bool,
    prepared_by: &str,
    user_id: &str,
) -> bool {
    can_booking_fees_approve(permissions, property_state, prepared, prepared_by, user_id)
}

pub fn can_import_prepare(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.configure") && has_perm(permissions, "pms.reservations")
}

pub fn can_import_approve(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.accounting.approve") && has_perm(permissions, "finance.read")
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImportAction {
    Preview { definition: Value },
    Approve {
        id: String,
        expected_version: i64,
        opening_journal_id: Option<String>,
    },
    Apply {
        id: String,
        expected_version: i64,
        property_id: String,
        property_version: i64,
    },
}

impl ImportAction {
    pub fn operation(&self) -> &'static str {
        match self {
            ImportAction::Preview { .. } => "preview",
            ImportAction::Approve { .. } => "approve",
            ImportAction::Apply { .. } => "apply",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportIntent {
    pub action: ImportAction,
    pub key: String,
}

pub const MAX_IMPORT_ROOM_TYPES: usize = 100;
pub const MAX_IMPORT_ROOMS: usize = 1000;
pub const MAX_IMPORT_RATES: usize = 200;
pub const MAX_IMPORT_GUESTS: usize = 2000;
pub const MAX_IMPORT_RESERVATIONS: usize = 500;
pub const MAX_IMPORT_MINOR: i64 = 1_000_000_000;

pub const MAX_CASH_MOVE_MINOR: i64 = 999_999_999;

fn imp_invalid(message: &str) -> PmsError {
    PmsError::Invalid(format!("Import JSON: {message}"))
}

fn imp_no_unknown(obj: &serde_json::Map<String, Value>, allowed: &[&str], what: &str) -> Result<(), PmsError> {
    if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(imp_invalid(&format!("{what} has an unknown field \"{key}\"")));
    }
    Ok(())
}

fn imp_text(obj: &serde_json::Map<String, Value>, field: &str, max: usize, what: &str) -> Result<String, PmsError> {
    match obj.get(field) {
        Some(Value::String(value)) if !value.is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control) => {
            Ok(value.clone())
        }
        _ => Err(imp_invalid(&format!("{what} needs a \"{field}\" of up to {max} characters"))),
    }
}

fn imp_key(obj: &serde_json::Map<String, Value>, field: &str, what: &str) -> Result<String, PmsError> {
    match obj.get(field) {
        Some(Value::String(value)) if !value.trim().is_empty() && value.trim().chars().count() <= 100 => {
            Ok(value.clone())
        }
        _ => Err(imp_invalid(&format!("{what} needs a \"{field}\" key of up to 100 characters"))),
    }
}

fn imp_opt_id(obj: &serde_json::Map<String, Value>, field: &str, max: usize, what: &str) -> Result<(), PmsError> {
    match obj.get(field) {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(value)) if !value.is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control) => {
            Ok(())
        }
        _ => Err(imp_invalid(&format!("{what} \"{field}\" must be up to {max} characters when present"))),
    }
}

fn imp_opt_text(obj: &serde_json::Map<String, Value>, field: &str, max: usize, what: &str) -> Result<(), PmsError> {
    match obj.get(field) {
        None => Ok(()),
        Some(Value::String(value)) if value.chars().count() <= max => Ok(()),
        _ => Err(imp_invalid(&format!("{what} \"{field}\" must be up to {max} characters when present"))),
    }
}

fn imp_int(obj: &serde_json::Map<String, Value>, field: &str, min: i64, max: i64, what: &str) -> Result<i64, PmsError> {
    match obj.get(field).and_then(Value::as_i64) {
        Some(value) if (min..=max).contains(&value) => Ok(value),
        _ => Err(imp_invalid(&format!("{what} needs an integer \"{field}\" between {min} and {max}"))),
    }
}

fn imp_date(obj: &serde_json::Map<String, Value>, field: &str, what: &str) -> Result<String, PmsError> {
    match obj.get(field) {
        Some(Value::String(value)) if parse_day(value).is_some() => Ok(value.clone()),
        _ => Err(imp_invalid(&format!("{what} needs a valid \"{field}\" date (YYYY-MM-DD)"))),
    }
}

fn imp_rows<'a>(obj: &'a serde_json::Map<String, Value>, field: &str, max: usize) -> Result<&'a Vec<Value>, PmsError> {
    match obj.get(field) {
        Some(Value::Array(rows)) if rows.len() <= max => Ok(rows),
        _ => Err(imp_invalid(&format!("\"{field}\" must be a list of at most {max} rows"))),
    }
}

fn imp_row<'a>(row: &'a Value, what: &str) -> Result<&'a serde_json::Map<String, Value>, PmsError> {
    row.as_object()
        .ok_or_else(|| imp_invalid(&format!("{what} must be an object")))
}

pub fn validate_import_definition(definition: &Value) -> Result<Value, PmsError> {
    let top = definition
        .as_object()
        .ok_or_else(|| imp_invalid("the import definition must be a JSON object"))?;
    imp_no_unknown(
        top,
        &[
            "propertyId",
            "expectedVersion",
            "cutoverDate",
            "source",
            "currency",
            "roomTypes",
            "rooms",
            "rates",
            "guests",
            "reservations",
        ],
        "the import definition",
    )?;
    imp_text(top, "propertyId", 160, "the import definition")?;
    imp_int(top, "expectedVersion", 1, i64::MAX, "the import definition")?;
    imp_date(top, "cutoverDate", "the import definition")?;
    let source = imp_text(top, "source", 100, "the import definition")?;
    if source.trim().is_empty() {
        return Err(imp_invalid("the import definition needs a \"source\""));
    }
    if top.get("currency").and_then(Value::as_str) != Some("THB") {
        return Err(imp_invalid("the import definition currency must be \"THB\""));
    }
    let room_types = imp_rows(top, "roomTypes", MAX_IMPORT_ROOM_TYPES)?;
    for row in room_types {
        let row = imp_row(row, "a room type row")?;
        imp_no_unknown(row, &["key", "existingId", "name", "capacity", "amenities"], "a room type row")?;
        imp_key(row, "key", "a room type row")?;
        imp_opt_id(row, "existingId", 160, "a room type row")?;
        imp_text(row, "name", 200, "a room type row")?;
        imp_int(row, "capacity", 1, 50, "a room type row")?;
        imp_opt_text(row, "amenities", 2000, "a room type row")?;
    }
    let rooms = imp_rows(top, "rooms", MAX_IMPORT_ROOMS)?;
    for row in rooms {
        let row = imp_row(row, "a room row")?;
        imp_no_unknown(row, &["key", "existingId", "number", "typeKey", "building", "floor"], "a room row")?;
        imp_key(row, "key", "a room row")?;
        imp_opt_id(row, "existingId", 160, "a room row")?;
        imp_text(row, "number", 100, "a room row")?;
        imp_key(row, "typeKey", "a room row")?;
        imp_opt_text(row, "building", 100, "a room row")?;
        imp_opt_text(row, "floor", 100, "a room row")?;
    }
    let rates = imp_rows(top, "rates", MAX_IMPORT_RATES)?;
    for row in rates {
        let row = imp_row(row, "a rate row")?;
        imp_no_unknown(row, &["key", "existingId", "name", "typeKey", "from", "to", "priceMinor"], "a rate row")?;
        imp_key(row, "key", "a rate row")?;
        imp_opt_id(row, "existingId", 160, "a rate row")?;
        imp_text(row, "name", 200, "a rate row")?;
        imp_key(row, "typeKey", "a rate row")?;
        imp_date(row, "from", "a rate row")?;
        imp_date(row, "to", "a rate row")?;
        imp_int(row, "priceMinor", 1, MAX_IMPORT_MINOR, "a rate row")?;
    }
    let guests = imp_rows(top, "guests", MAX_IMPORT_GUESTS)?;
    for row in guests {
        let row = imp_row(row, "a guest row")?;
        imp_no_unknown(row, &["key", "existingId", "partyId", "name", "email", "phone"], "a guest row")?;
        imp_key(row, "key", "a guest row")?;
        imp_opt_id(row, "existingId", 160, "a guest row")?;
        imp_opt_id(row, "partyId", 160, "a guest row")?;
        imp_text(row, "name", 200, "a guest row")?;
        imp_opt_text(row, "email", 200, "a guest row")?;
        imp_opt_text(row, "phone", 100, "a guest row")?;
    }
    let reservations = imp_rows(top, "reservations", MAX_IMPORT_RESERVATIONS)?;
    for row in reservations {
        let row = imp_row(row, "a reservation row")?;
        imp_no_unknown(
            row,
            &[
                "key",
                "guestKey",
                "typeKey",
                "rateKey",
                "roomKey",
                "arrival",
                "departure",
                "adults",
                "state",
                "openingInvoiceId",
                "opening",
            ],
            "a reservation row",
        )?;
        imp_key(row, "key", "a reservation row")?;
        imp_key(row, "guestKey", "a reservation row")?;
        imp_key(row, "typeKey", "a reservation row")?;
        imp_key(row, "rateKey", "a reservation row")?;
        imp_opt_id(row, "roomKey", 160, "a reservation row")?;
        imp_date(row, "arrival", "a reservation row")?;
        imp_date(row, "departure", "a reservation row")?;
        imp_int(row, "adults", 1, 50, "a reservation row")?;
        if !matches!(row.get("state").and_then(Value::as_str), Some("reserved" | "in_house")) {
            return Err(imp_invalid("a reservation row \"state\" must be \"reserved\" or \"in_house\""));
        }
        imp_opt_id(row, "openingInvoiceId", 160, "a reservation row")?;
        if let Some(opening) = row.get("opening") {
            let opening = imp_row(opening, "a reservation opening row")?;
            imp_no_unknown(opening, &["due", "advance", "advanceTax", "deposit"], "a reservation opening row")?;
            for field in ["due", "advance", "advanceTax", "deposit"] {
                if opening.contains_key(field) {
                    imp_int(opening, field, 0, MAX_IMPORT_MINOR, "a reservation opening row")?;
                }
            }
        }
    }
    Ok(definition.clone())
}

pub fn import_definition_totals(definition: &Value) -> Result<(ImportCounts, ImportTotals), PmsError> {
    let top = definition
        .as_object()
        .ok_or_else(|| imp_invalid("the import definition must be a JSON object"))?;
    let counts = ImportCounts {
        room_types: imp_rows(top, "roomTypes", MAX_IMPORT_ROOM_TYPES)?.len() as i64,
        rooms: imp_rows(top, "rooms", MAX_IMPORT_ROOMS)?.len() as i64,
        rates: imp_rows(top, "rates", MAX_IMPORT_RATES)?.len() as i64,
        guests: imp_rows(top, "guests", MAX_IMPORT_GUESTS)?.len() as i64,
        reservations: imp_rows(top, "reservations", MAX_IMPORT_RESERVATIONS)?.len() as i64,
    };
    let mut totals = ImportTotals {
        due: 0,
        advance: 0,
        advance_tax: 0,
        deposit: 0,
    };
    for row in imp_rows(top, "reservations", MAX_IMPORT_RESERVATIONS)? {
        let row = imp_row(row, "a reservation row")?;
        if let Some(opening) = row.get("opening") {
            let opening = imp_row(opening, "a reservation opening row")?;
            totals.due += opening.get("due").and_then(Value::as_i64).unwrap_or(0);
            totals.advance += opening.get("advance").and_then(Value::as_i64).unwrap_or(0);
            totals.advance_tax += opening.get("advanceTax").and_then(Value::as_i64).unwrap_or(0);
            totals.deposit += opening.get("deposit").and_then(Value::as_i64).unwrap_or(0);
        }
    }
    Ok((counts, totals))
}

fn imp_decision_id(id: &str, what: &str) -> Result<(), PmsError> {
    if id.is_empty() || id.chars().count() > 160 || id.chars().any(char::is_control) {
        return Err(PmsError::Invalid(format!("{what} needs a batch id of up to 160 characters")));
    }
    Ok(())
}

pub fn build_import_body(intent: &ImportIntent) -> Result<Value, PmsError> {
    if !valid_command_key(&intent.key) {
        return Err(PmsError::Invalid("This import action could not start safely on this device. Reload the page, then try again.".to_owned()));
    }
    match &intent.action {
        ImportAction::Preview { definition } => {
            let definition = validate_import_definition(definition)?;
            Ok(serde_json::json!({"action": "preview", "input": definition}))
        }
        ImportAction::Approve {
            id,
            expected_version,
            opening_journal_id,
        } => {
            imp_decision_id(id, "Approval")?;
            if *expected_version < 1 {
                return Err(PmsError::Invalid("Approval needs the current batch version. Reload the batches, then try again.".to_owned()));
            }
            if let Some(journal) = opening_journal_id {
                imp_decision_id(journal, "Approval")?;
            }
            Ok(serde_json::json!({
                "action": "approve",
                "input": {
                    "id": id,
                    "expectedVersion": expected_version,
                    "openingJournalId": opening_journal_id,
                },
            }))
        }
        ImportAction::Apply {
            id,
            expected_version,
            property_id,
            property_version,
        } => {
            imp_decision_id(id, "Applying the batch")?;
            if *expected_version < 1 || *property_version < 1 || property_id.trim().is_empty() {
                return Err(PmsError::Invalid("Applying needs the current batch and hotel versions. Reload the batches, then try again.".to_owned()));
            }
            Ok(serde_json::json!({
                "action": "apply",
                "input": {"id": id, "expectedVersion": expected_version},
            }))
        }
    }
}

pub fn parse_signed_minor(value: &str) -> Option<i64> {
    let text = value.trim();
    if let Some(rest) = text.strip_prefix('-') {
        parse_minor(rest).map(|minor| -minor)
    } else if let Some(rest) = text.strip_prefix('+') {
        parse_minor(rest)
    } else {
        parse_minor(text)
    }
}

pub fn parse_minor(value: &str) -> Option<i64> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (text, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || frac.len() > 2
        || !frac.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let frac: i64 = if frac.is_empty() {
        0
    } else if frac.len() == 1 {
        frac.parse::<i64>().ok()? * 10
    } else {
        frac.parse().ok()?
    };
    let minor = whole.checked_mul(100)?.checked_add(frac)?;
    if minor > MAX_LATE_FEE_MINOR {
        return None;
    }
    Some(minor)
}

fn room_input(
    stay_id: &str,
    room_id: &str,
    reason: &str,
    stay_version: i64,
) -> Result<Value, PmsError> {
    if !valid_room_id(room_id) {
        return Err(PmsError::Invalid("choose a room for this stay".into()));
    }
    let reason = reason.trim();
    if reason.chars().count() > 2000 {
        return Err(PmsError::Invalid(
            "reason is too long (up to 2000 characters)".into(),
        ));
    }
    Ok(serde_json::json!({
        "id": stay_id,
        "roomId": room_id,
        "reason": reason,
        "expectedStayVersion": stay_version,
    }))
}

fn void_input(
    stay_id: &str,
    reason: &str,
    stay_version: i64,
    message: &str,
) -> Result<Value, PmsError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 2000 {
        return Err(PmsError::Invalid(message.into()));
    }
    Ok(serde_json::json!({
        "id": stay_id,
        "reason": reason,
        "expectedStayVersion": stay_version,
        "expectedVersion": stay_version,
    }))
}

pub fn build_stay_command(
    property_id: &str,
    property_version: i64,
    stay_version: Option<i64>,
    intent: &StayIntent,
) -> Result<Value, PmsError> {
    if !valid_id(property_id) || property_version < 1 {
        return Err(bad("missing hotel version in PMS response"));
    }
    if stay_version.is_some_and(|version| version < 1) {
        return Err(bad("missing stay version in PMS response"));
    }
    let Some(stay_version) = stay_version else {
        return Err(bad("missing stay version in PMS response"));
    };
    if !valid_id(&intent.stay_id) {
        return Err(PmsError::Invalid("stay id is required".into()));
    }
    if !valid_command_key(&intent.key) {
        return Err(PmsError::Invalid(
            "this action could not start safely".into(),
        ));
    }
    let input = match &intent.action {
        StayAction::CheckIn | StayAction::PreviewCheckout => {
            serde_json::json!({
                "id": intent.stay_id,
                "expectedStayVersion": stay_version,
            })
        }
        StayAction::CheckOut {
            late_fee_minor,
            reason,
        } => {
            if !(0..=MAX_LATE_FEE_MINOR).contains(late_fee_minor) {
                return Err(PmsError::Invalid(
                    "late fee is outside the allowed range".into(),
                ));
            }
            let reason = reason.trim();
            if reason.chars().count() > 2000 {
                return Err(PmsError::Invalid(
                    "reason is too long (up to 2000 characters)".into(),
                ));
            }
            serde_json::json!({
                "id": intent.stay_id,
                "lateFee": late_fee_minor,
                "reason": reason,
                "expectedStayVersion": stay_version,
            })
        }
        StayAction::AssignRoom { room_id, reason } => {
            room_input(&intent.stay_id, room_id, reason, stay_version)?
        }
        StayAction::MoveRoom { room_id, reason } => {
            room_input(&intent.stay_id, room_id, reason, stay_version)?
        }
        StayAction::ChangeGuest { guest_id } => {
            if !valid_id(guest_id) {
                return Err(PmsError::Invalid("choose a guest for this stay".into()));
            }
            serde_json::json!({
                "id": intent.stay_id,
                "guestId": guest_id,
                "expectedStayVersion": stay_version,
            })
        }
        StayAction::RouteGuestAccount { guest_account_id } => {
            if !valid_id(guest_account_id) {
                return Err(PmsError::Invalid(
                    "choose a guest account for this stay".into(),
                ));
            }
            serde_json::json!({
                "id": intent.stay_id,
                "guestAccountId": guest_account_id,
                "expectedStayVersion": stay_version,
            })
        }
        StayAction::ChangeDates {
            arrival,
            departure,
            rate_id,
            reason,
        } => {
            let arrival = arrival.trim();
            let departure = departure.trim();
            let (Some(arrival_days), Some(departure_days)) =
                (parse_day(arrival), parse_day(departure))
            else {
                return Err(PmsError::Invalid(
                    "choose valid arrival and departure dates".into(),
                ));
            };
            if departure_days <= arrival_days || departure_days - arrival_days > 730 {
                return Err(PmsError::Invalid(
                    "departure must be after arrival, within 730 nights".into(),
                ));
            }
            if !valid_id(rate_id) {
                return Err(PmsError::Invalid(
                    "choose a rate plan for these dates".into(),
                ));
            }
            let reason = req_reason(
                reason,
                1,
                "give a reason for changing these dates (up to 2000 characters)",
            )?;
            serde_json::json!({
                "id": intent.stay_id,
                "arrival": arrival,
                "departure": departure,
                "rateId": rate_id,
                "reason": reason,
                "expectedStayVersion": stay_version,
            })
        }
        StayAction::Upgrade {
            room_id,
            rate_id,
            reason,
        } => {
            if !valid_room_id(room_id) {
                return Err(PmsError::Invalid("choose a room for this upgrade".into()));
            }
            if !valid_id(rate_id) {
                return Err(PmsError::Invalid(
                    "choose a rate plan for the new room".into(),
                ));
            }
            let reason = req_reason(
                reason,
                1,
                "give a reason for upgrading this stay (up to 2000 characters)",
            )?;
            serde_json::json!({
                "id": intent.stay_id,
                "roomId": room_id,
                "rateId": rate_id,
                "reason": reason,
                "expectedStayVersion": stay_version,
            })
        }
        StayAction::Cancel { reason } => void_input(
            &intent.stay_id,
            reason,
            stay_version,
            "give a cancellation reason (up to 2000 characters)",
        )?,
        StayAction::NoShow { reason } => void_input(
            &intent.stay_id,
            reason,
            stay_version,
            "give a no-show reason (up to 2000 characters)",
        )?,
    };
    Ok(serde_json::json!({
        "operation": intent.action.operation(),
        "propertyId": property_id,
        "expectedVersion": property_version,
        "input": input,
    }))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReservationGuestInput {
    pub name: String,
    pub email: String,
    pub phone: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReservationLineInput {
    pub type_id: String,
    pub rate_id: String,
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub quantity: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SectionAction {
    TaskCreate { room_id: String, kind: String, date: String },
    TaskAssign { task_id: String, assignee_id: String, priority: String },
    TaskStart { task_id: String, checked: Vec<String>, notes: String },
    TaskComplete { task_id: String, checked: Vec<String>, notes: String },
    TaskInspect { task_id: String },
    MaintenanceOpen { room_id: String, from: String, to: String, reason: String },
    MaintenanceClose { block_id: String },
    NightStart,
    NightResume { night_id: String },
    ReservationCreate {
        guest_id: Option<String>,
        guest: Option<ReservationGuestInput>,
        source: String,
        business_date: String,
        rooms: Vec<ReservationLineInput>,
    },
    ReservationCancel { reservation_id: String, reason: String },
    ReservationNoShow { reservation_id: String, reason: String },
    BlockCreate {
        name: String,
        type_id: String,
        from: String,
        to: String,
        release_date: String,
        quantity: i64,
    },
    BlockRelease { block_id: String },
    RoomSave {
        id: Option<String>,
        number: String,
        type_id: String,
        building: String,
        floor: String,
        active: bool,
    },
    RoomDnd { room_id: String, dnd: bool },
    RoomObserve { room_id: String, occupied: bool },
    RoomTypeSave {
        id: Option<String>,
        name: String,
        capacity: i64,
        amenities: String,
    },
    RateSave {
        id: Option<String>,
        name: String,
        type_id: String,
        from: String,
        to: String,
        price_minor: i64,
        extra_adult_minor: i64,
        included_guests: i64,
        min_nights: i64,
        max_nights: i64,
        stop_sell: bool,
        closed_arrival: bool,
        closed_departure: bool,
        market: String,
        party_id: String,
        package: String,
        active: bool,
    },
    RateCalendar {
        id: String,
        from: String,
        to: String,
        price_minor: i64,
        stop_sell: bool,
        closed_arrival: bool,
        closed_departure: bool,
    },
    ChargeAdd { account_id: String, price_minor: i64, description: String },
    PaymentReceive { account_id: String, amount_minor: i64, method: String, reference: String, shift_id: String },
    PaymentDeposit { account_id: String, amount_minor: i64, method: String, reference: String, shift_id: String },
    PaymentApplyDeposit { account_id: String, amount_minor: i64, reason: String },
    PaymentTransferRequest { account_id: String, shift_id: String, amount_minor: i64, reference: String, kind: String },
    PaymentTransferCancel { transfer_id: String, expected_version: i64 },
    PaymentTransferVerify { transfer_id: String, expected_version: i64, bank_transaction_id: String, bank_version: i64 },
    OtaSettle { account_id: String, gross_minor: i64, commission_minor: i64, fees_minor: i64, reference: String, shift_id: String },
    RefundRequest { account_id: String, amount_minor: i64, pocket: String, reason: String },
    RefundApprove { refund_id: String },
    RefundReject { refund_id: String },
    RefundPay { refund_id: String, method: String, reference: String, shift_id: String },
    GuestAccountCreate { guest_id: String, reservation_id: String, name: String },
    GuestAccountUpdate { account_id: String, name: String },
    GuestAccountTransfer { account_id: String, entry_id: String, to_account_id: String, reason: String },
    GuestAccountClose { account_id: String },
    GuestAccountMerge { account_id: String, to_account_id: String },
    ShiftOpen { name: String, opening_minor: i64 },
    CashMove { shift_id: String, amount_minor: i64, reason: String },
    ShiftClose { shift_id: String, counted_minor: i64, handover: String },
    ShiftReview { shift_id: String },
    CreditRequest { party_id: String, limit_minor: i64, terms: i64 },
    CreditApprove { credit_id: String },
    CreditReject { credit_id: String },
    GuestAccountCredit { account_id: String, credit_id: String },
    GuestAccountAdjustment {
        account_id: String,
        original_entry_id: Option<String>,
        description: String,
        net_minor: i64,
        service_minor: i64,
        tax_minor: i64,
        total_minor: i64,
    },
    ChargeCorrectionRequest { entry_id: String, reason: String },
    ChargeCorrectionReview {
        correction_id: String,
        expected_version: i64,
        approve: bool,
        reason: String,
    },
    GuestSave {
        id: Option<String>,
        name: String,
        email: String,
        phone: String,
        nationality: String,
        document_ref: String,
        notes: String,
        preferred_language: Option<String>,
        room_preference: Option<String>,
    },
    ServiceRequest {
        guest_id: String,
        request_id: Option<String>,
        text: String,
        state: String,
    },
    ItemSave {
        id: Option<String>,
        name: String,
        kind: String,
        product_id: String,
        warehouse_id: String,
        price_minor: i64,
    },
    MinibarCharge {
        item_id: String,
        quantity: i64,
        room_id: String,
        guest_account_id: String,
        reason: String,
    },
    SupplyConsume {
        item_id: String,
        quantity: i64,
        room_id: String,
        guest_account_id: String,
        reason: String,
    },
    LinenReceive {
        item_id: String,
        quantity: i64,
        room_id: String,
        guest_account_id: String,
        reason: String,
    },
    LinenIssue {
        item_id: String,
        quantity: i64,
        room_id: String,
        guest_account_id: String,
        reason: String,
    },
    LinenReturn {
        item_id: String,
        quantity: i64,
        room_id: String,
        guest_account_id: String,
        reason: String,
    },
    LinenWash {
        item_id: String,
        quantity: i64,
        room_id: String,
        guest_account_id: String,
        reason: String,
    },
    LinenClean {
        item_id: String,
        quantity: i64,
        room_id: String,
        guest_account_id: String,
        reason: String,
    },
    LinenLoss {
        item_id: String,
        quantity: i64,
        room_id: String,
        guest_account_id: String,
        reason: String,
    },
    LostSave {
        id: Option<String>,
        description: String,
        room_id: String,
        guest_id: String,
        location: String,
        notes: String,
        found_date: String,
    },
    LostRelease {
        id: String,
        state: String,
        notes: String,
    },
    PropertyCreate {
        name: String,
        branch_id: String,
        business_date: String,
    },
    PropertySave {
        name: String,
        country: String,
        timezone: String,
        check_in: String,
        check_out: String,
        cancellation_policy: String,
    },
    PropertyEnable,
    AccountingSave {
        chart_id: String,
        accounts: Vec<(String, String)>,
        tax_bps: i64,
        service_bps: i64,
        tax_inclusive: bool,
        advance_tax: bool,
    },
    AccountingApprove,
    AccountingBootstrap {
        chart_id: String,
        accounts: Vec<(String, String)>,
        tax_bps: i64,
        service_bps: i64,
        tax_inclusive: bool,
        advance_tax: bool,
        finance_reviewed: bool,
    },
    BookingFeesPrepare {
        account: String,
    },
    BookingFeesApprove,
    OnlineAccountingPrepare {
        refund_payable: String,
        unallocated: String,
    },
    OnlineAccountingApprove,
    BookingSave {
        published: bool,
        description: String,
        address: String,
        contact_email: String,
        contact_phone: String,
        cancellation_days: i64,
        cancellation_time: String,
        images: Vec<BookingImage>,
        room_content: Vec<BookingRoomContent>,
        rate_ids: Vec<String>,
    },
    BookingRetryEmail {
        email_id: String,
    },
}

impl SectionAction {
    pub fn operation(&self) -> &'static str {
        match self {
            SectionAction::TaskCreate { .. } => "task.create",
            SectionAction::TaskAssign { .. } => "task.assign",
            SectionAction::TaskStart { .. } => "task.start",
            SectionAction::TaskComplete { .. } => "task.complete",
            SectionAction::TaskInspect { .. } => "task.inspect",
            SectionAction::MaintenanceOpen { .. } => "maintenance.open",
            SectionAction::MaintenanceClose { .. } => "maintenance.close",
            SectionAction::NightStart => "night.start",
            SectionAction::NightResume { .. } => "night.resume",
            SectionAction::ReservationCreate { .. } => "reservation.create",
            SectionAction::ReservationCancel { .. } => "reservation.cancel",
            SectionAction::ReservationNoShow { .. } => "reservation.no_show",
            SectionAction::BlockCreate { .. } => "block.create",
            SectionAction::BlockRelease { .. } => "block.release",
            SectionAction::RoomSave { .. } => "room.save",
            SectionAction::RoomDnd { .. } => "room.dnd",
            SectionAction::RoomObserve { .. } => "room.observe",
            SectionAction::RoomTypeSave { .. } => "room_type.save",
            SectionAction::RateSave { .. } => "rate.save",
            SectionAction::RateCalendar { .. } => "rate.calendar",
            SectionAction::ChargeAdd { .. } => "charge.add",
            SectionAction::PaymentReceive { .. } => "payment.receive",
            SectionAction::PaymentDeposit { .. } => "payment.deposit",
            SectionAction::PaymentApplyDeposit { .. } => "payment.apply_deposit",
            SectionAction::PaymentTransferRequest { .. } => "payment.request_transfer",
            SectionAction::PaymentTransferCancel { .. } => "payment.cancel_transfer",
            SectionAction::PaymentTransferVerify { .. } => "payment.verify_transfer",
            SectionAction::OtaSettle { .. } => "ota.settle",
            SectionAction::RefundRequest { .. } => "refund.request",
            SectionAction::RefundApprove { .. } => "refund.approve",
            SectionAction::RefundReject { .. } => "refund.reject",
            SectionAction::RefundPay { .. } => "refund.pay",
            SectionAction::GuestAccountCreate { .. } => "guest_account.create",
            SectionAction::GuestAccountUpdate { .. } => "guest_account.update",
            SectionAction::GuestAccountTransfer { .. } => "guest_account.transfer",
            SectionAction::GuestAccountClose { .. } => "guest_account.close",
            SectionAction::GuestAccountMerge { .. } => "guest_account.merge",
            SectionAction::ShiftOpen { .. } => "shift.open",
            SectionAction::CashMove { .. } => "cash.move",
            SectionAction::ShiftClose { .. } => "shift.close",
            SectionAction::ShiftReview { .. } => "shift.review",
            SectionAction::CreditRequest { .. } => "credit.request",
            SectionAction::CreditApprove { .. } => "credit.approve",
            SectionAction::CreditReject { .. } => "credit.reject",
            SectionAction::GuestAccountCredit { .. } => "guest_account.credit",
            SectionAction::GuestAccountAdjustment { .. } => "guest_account.adjustment",
            SectionAction::ChargeCorrectionRequest { .. } => "charge.correction.request",
            SectionAction::ChargeCorrectionReview { .. } => "charge.correction.review",
            SectionAction::GuestSave { .. } => "guest.save",
            SectionAction::ServiceRequest { .. } => "guest.service_request",
            SectionAction::ItemSave { .. } => "item.save",
            SectionAction::MinibarCharge { .. } => "minibar.charge",
            SectionAction::SupplyConsume { .. } => "supply.consume",
            SectionAction::LinenReceive { .. } => "linen.receive",
            SectionAction::LinenIssue { .. } => "linen.issue",
            SectionAction::LinenReturn { .. } => "linen.return",
            SectionAction::LinenWash { .. } => "linen.wash",
            SectionAction::LinenClean { .. } => "linen.clean",
            SectionAction::LinenLoss { .. } => "linen.loss",
            SectionAction::LostSave { .. } => "lost.save",
            SectionAction::LostRelease { .. } => "lost.release",
            SectionAction::PropertyCreate { .. } => "property.create",
            SectionAction::PropertySave { .. } => "property.save",
            SectionAction::PropertyEnable => "property.enable",
            SectionAction::AccountingSave { .. } => "accounting.save",
            SectionAction::AccountingApprove => "accounting.approve",
            SectionAction::AccountingBootstrap { .. } => "accounting.bootstrap",
            SectionAction::BookingFeesPrepare { .. } => "booking_fees.prepare",
            SectionAction::BookingFeesApprove => "booking_fees.approve",
            SectionAction::OnlineAccountingPrepare { .. } => "online_accounting.prepare",
            SectionAction::OnlineAccountingApprove => "online_accounting.approve",
            SectionAction::BookingSave { .. } => "booking.save",
            SectionAction::BookingRetryEmail { .. } => "booking.retry_email",
        }
    }

    pub fn target_id(&self) -> Option<&str> {
        match self {
            SectionAction::TaskCreate { room_id, .. }
            | SectionAction::MaintenanceOpen { room_id, .. } => Some(room_id),
            SectionAction::TaskAssign { task_id, .. }
            | SectionAction::TaskStart { task_id, .. }
            | SectionAction::TaskComplete { task_id, .. }
            | SectionAction::TaskInspect { task_id } => Some(task_id),
            SectionAction::MaintenanceClose { block_id } => Some(block_id),
            SectionAction::NightResume { night_id } => Some(night_id),
            SectionAction::ReservationCancel { reservation_id, .. }
            | SectionAction::ReservationNoShow { reservation_id, .. } => Some(reservation_id),
            SectionAction::BlockRelease { block_id } => Some(block_id),
            SectionAction::RoomSave { id, .. } => id.as_deref(),
            SectionAction::RoomDnd { room_id, .. }
            | SectionAction::RoomObserve { room_id, .. } => Some(room_id),
            SectionAction::RoomTypeSave { id, .. } => id.as_deref(),
            SectionAction::RateSave { id, .. } => id.as_deref(),
            SectionAction::RateCalendar { id, .. } => Some(id),
            SectionAction::ChargeAdd { account_id, .. }
            | SectionAction::PaymentReceive { account_id, .. }
            | SectionAction::PaymentDeposit { account_id, .. }
            | SectionAction::PaymentApplyDeposit { account_id, .. }
            | SectionAction::PaymentTransferRequest { account_id, .. }
            | SectionAction::RefundRequest { account_id, .. }
            | SectionAction::GuestAccountUpdate { account_id, .. }
            | SectionAction::GuestAccountTransfer { account_id, .. }
            | SectionAction::GuestAccountClose { account_id, .. }
            | SectionAction::GuestAccountMerge { account_id, .. }
            | SectionAction::GuestAccountAdjustment { account_id, .. }
            | SectionAction::OtaSettle { account_id, .. } => Some(account_id),
            SectionAction::RefundApprove { refund_id }
            | SectionAction::RefundReject { refund_id }
            | SectionAction::RefundPay { refund_id, .. } => Some(refund_id),
            SectionAction::BookingRetryEmail { email_id } => Some(email_id),
            SectionAction::ChargeCorrectionRequest { .. }
            | SectionAction::ChargeCorrectionReview { .. }
            | SectionAction::PaymentTransferCancel { .. }
            | SectionAction::PaymentTransferVerify { .. } => None,
            SectionAction::CashMove { shift_id, .. }
            | SectionAction::ShiftClose { shift_id, .. }
            | SectionAction::ShiftReview { shift_id } => Some(shift_id),
            SectionAction::CreditApprove { credit_id }
            | SectionAction::CreditReject { credit_id } => Some(credit_id),
            SectionAction::GuestAccountCredit { account_id, .. } => Some(account_id),
            SectionAction::GuestSave { id, .. } => id.as_deref(),
            SectionAction::ServiceRequest { guest_id, .. } => Some(guest_id),
            SectionAction::ItemSave { id, .. } => id.as_deref(),
            SectionAction::MinibarCharge { item_id, .. }
            | SectionAction::SupplyConsume { item_id, .. }
            | SectionAction::LinenReceive { item_id, .. }
            | SectionAction::LinenIssue { item_id, .. }
            | SectionAction::LinenReturn { item_id, .. }
            | SectionAction::LinenWash { item_id, .. }
            | SectionAction::LinenClean { item_id, .. }
            | SectionAction::LinenLoss { item_id, .. } => Some(item_id),
            SectionAction::LostSave { id, .. } => id.as_deref(),
            SectionAction::LostRelease { id, .. } => Some(id),
            SectionAction::ShiftOpen { .. }
            | SectionAction::CreditRequest { .. }
            | SectionAction::NightStart
            | SectionAction::BlockCreate { .. }
            | SectionAction::ReservationCreate { .. }
            | SectionAction::GuestAccountCreate { .. }
            | SectionAction::PropertyCreate { .. }
            | SectionAction::PropertySave { .. }
            | SectionAction::PropertyEnable
            | SectionAction::AccountingSave { .. }
            | SectionAction::AccountingApprove
            | SectionAction::AccountingBootstrap { .. }
            | SectionAction::BookingFeesPrepare { .. }
            | SectionAction::BookingFeesApprove
            | SectionAction::OnlineAccountingPrepare { .. }
            | SectionAction::OnlineAccountingApprove
            | SectionAction::BookingSave { .. } => None,
        }
    }

    pub fn target_kind(&self) -> Option<&'static str> {
        match self {
            SectionAction::TaskCreate { .. } | SectionAction::MaintenanceOpen { .. } => {
                Some("room")
            }
            SectionAction::TaskAssign { .. }
            | SectionAction::TaskStart { .. }
            | SectionAction::TaskComplete { .. }
            | SectionAction::TaskInspect { .. } => Some("task"),
            SectionAction::MaintenanceClose { .. } => Some("block"),
            SectionAction::NightResume { .. } => Some("night"),
            SectionAction::ReservationCancel { .. }
            | SectionAction::ReservationNoShow { .. } => Some("reservation"),
            SectionAction::BlockRelease { .. } => Some("block"),
            SectionAction::RoomSave { id: Some(_), .. } => Some("room"),
            SectionAction::RoomDnd { .. } | SectionAction::RoomObserve { .. } => Some("room"),
            SectionAction::RoomTypeSave { id: Some(_), .. } => Some("room_type"),
            SectionAction::RateSave { id: Some(_), .. } => Some("rate"),
            SectionAction::RateCalendar { .. } => Some("rate"),
            SectionAction::ChargeAdd { .. }
            | SectionAction::PaymentReceive { .. }
            | SectionAction::PaymentDeposit { .. }
            | SectionAction::PaymentApplyDeposit { .. }
            | SectionAction::PaymentTransferRequest { .. }
            | SectionAction::RefundRequest { .. }
            | SectionAction::GuestAccountUpdate { .. }
            | SectionAction::GuestAccountTransfer { .. }
            | SectionAction::GuestAccountClose { .. }
            | SectionAction::GuestAccountMerge { .. }
            | SectionAction::GuestAccountAdjustment { .. }
            | SectionAction::OtaSettle { .. } => Some("guest_account"),
            SectionAction::RefundApprove { .. }
            | SectionAction::RefundReject { .. }
            | SectionAction::RefundPay { .. } => Some("refund"),
            SectionAction::ShiftOpen { .. } => None,
            SectionAction::CashMove { .. }
            | SectionAction::ShiftClose { .. }
            | SectionAction::ShiftReview { .. } => Some("shift"),
            SectionAction::CreditApprove { .. } | SectionAction::CreditReject { .. } => {
                Some("credit")
            }
            SectionAction::GuestAccountCredit { .. } => Some("guest_account"),
            SectionAction::GuestSave { id: Some(_), .. } => Some("guest"),
            SectionAction::ServiceRequest { .. } => Some("guest"),
            SectionAction::ItemSave { id: Some(_), .. } => Some("item"),
            SectionAction::MinibarCharge { .. }
            | SectionAction::SupplyConsume { .. }
            | SectionAction::LinenReceive { .. }
            | SectionAction::LinenIssue { .. }
            | SectionAction::LinenReturn { .. }
            | SectionAction::LinenWash { .. }
            | SectionAction::LinenClean { .. }
            | SectionAction::LinenLoss { .. } => Some("item"),
            SectionAction::LostSave { id: Some(_), .. } => Some("lost"),
            SectionAction::LostRelease { .. } => Some("lost"),
            SectionAction::NightStart
            | SectionAction::CreditRequest { .. }
            | SectionAction::BlockCreate { .. }
            | SectionAction::ReservationCreate { .. }
            | SectionAction::GuestAccountCreate { .. }
            | SectionAction::GuestSave { id: None, .. }
            | SectionAction::RoomSave { id: None, .. }
            | SectionAction::RoomTypeSave { id: None, .. }
            | SectionAction::RateSave { id: None, .. }
            | SectionAction::ItemSave { id: None, .. }
            | SectionAction::LostSave { id: None, .. }
            | SectionAction::PropertyCreate { .. }
            | SectionAction::PropertySave { .. }
            | SectionAction::PropertyEnable
            | SectionAction::AccountingSave { .. }
            | SectionAction::AccountingApprove
            | SectionAction::AccountingBootstrap { .. }
            | SectionAction::BookingFeesPrepare { .. }
            | SectionAction::BookingFeesApprove
            | SectionAction::OnlineAccountingPrepare { .. }
            | SectionAction::OnlineAccountingApprove
            | SectionAction::BookingSave { .. }
            | SectionAction::BookingRetryEmail { .. }
            | SectionAction::ChargeCorrectionRequest { .. }
            | SectionAction::ChargeCorrectionReview { .. }
            | SectionAction::PaymentTransferCancel { .. }
            | SectionAction::PaymentTransferVerify { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SectionIntent {
    pub target_id: String,
    pub action: SectionAction,
    pub key: String,
}

fn req_reason(reason: &str, min: usize, message: &str) -> Result<String, PmsError> {
    let reason = reason.trim();
    let len = reason.chars().count();
    if len < min || len > 2000 {
        return Err(PmsError::Invalid(message.into()));
    }
    Ok(reason.to_owned())
}

fn opt_notes(notes: &str) -> Result<String, PmsError> {
    let notes = notes.trim();
    if notes.chars().count() > 2000 {
        return Err(PmsError::Invalid(
            "notes are too long (up to 2000 characters)".into(),
        ));
    }
    Ok(notes.to_owned())
}

fn opt_field(value: &str, message: &str) -> Result<String, PmsError> {
    let value = value.trim();
    if value.chars().count() > 2000 {
        return Err(PmsError::Invalid(message.into()));
    }
    Ok(value.to_owned())
}

fn checked_list(checked: &[String]) -> Result<Vec<String>, PmsError> {
    if checked.len() > 200 {
        return Err(PmsError::Invalid("checklist is too long".into()));
    }
    let mut out = Vec::with_capacity(checked.len());
    for item in checked {
        let item = item.trim();
        if item.chars().count() > 2000 {
            return Err(PmsError::Invalid(
                "a checklist entry is too long (up to 2000 characters)".into(),
            ));
        }
        out.push(item.to_owned());
    }
    Ok(out)
}

fn movement_input(
    item_id: &str,
    quantity: i64,
    room_id: &str,
    guest_account_id: &str,
    reason: &str,
    require_reason: bool,
    require_account: bool,
) -> Result<Value, PmsError> {
    if !(1..=MAX_QUANTITY).contains(&quantity) {
        return Err(PmsError::Invalid(
            "enter a quantity between 1 and 100000".into(),
        ));
    }
    let room_id = opt_field(room_id, "room is too long (up to 2000 characters)")?;
    let guest_account_id =
        opt_field(guest_account_id, "guest account is too long (up to 2000 characters)")?;
    if require_account && !valid_id(&guest_account_id) {
        return Err(PmsError::Invalid(
            "choose a guest account for this minibar charge".into(),
        ));
    }
    let reason = if require_reason {
        req_reason(reason, 1, "give the reason for this linen loss (up to 2000 characters)")?
    } else {
        opt_notes(reason)?
    };
    Ok(serde_json::json!({
        "itemId": item_id,
        "quantity": quantity,
        "roomId": room_id,
        "guestAccountId": guest_account_id,
        "reason": reason,
    }))
}

pub(crate) fn valid_email_ui(value: &str) -> bool {
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !value.chars().any(|ch| ch.is_whitespace() || ch.is_control())
}

fn valid_hh_mm(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 5
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2] == b':'
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
}

fn valid_cancellation_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 5
        && bytes[2] == b':'
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
        && (bytes[0] - b'0') * 10 + (bytes[1] - b'0') <= 23
        && bytes[3] - b'0' <= 5
}

fn booking_images(images: &[BookingImage]) -> Result<Value, PmsError> {
    if images.len() > 12 {
        return Err(PmsError::Invalid(
            "at most 12 images can be saved here".into(),
        ));
    }
    let mut out = Vec::with_capacity(images.len());
    for image in images {
        if !valid_id(&image.publication_id) {
            return Err(PmsError::Invalid("choose an approved image here".into()));
        }
        let alt = image.alt.trim();
        if alt.is_empty() || alt.chars().count() > 500 {
            return Err(PmsError::Invalid(
                "describe every image here (up to 500 characters)".into(),
            ));
        }
        out.push(serde_json::json!({"publicationId": image.publication_id, "alt": alt}));
    }
    Ok(Value::Array(out))
}

fn valid_bps(value: i64) -> bool {
    (0..=10_000).contains(&value)
}

fn accounting_accounts(
    accounts: &[(String, String)],
    require_all: bool,
) -> Result<Value, PmsError> {
    if accounts.len() > 32 || (require_all && accounts.len() != ACCOUNT_KEYS.len()) {
        return Err(PmsError::Invalid(
            "enter every control account for this hotel".into(),
        ));
    }
    let mut object = serde_json::Map::new();
    for (key, value) in accounts {
        if !ACCOUNT_KEYS.contains(&key.as_str()) || object.contains_key(key) {
            return Err(PmsError::Invalid(
                "enter every control account for this hotel".into(),
            ));
        }
        let value = value.trim();
        if require_all && !valid_id(value) {
            return Err(PmsError::Invalid(
                "enter every control account for this hotel".into(),
            ));
        }
        if !value.is_empty() && !valid_id(value) {
            return Err(PmsError::Invalid(
                "enter a valid control account for this hotel".into(),
            ));
        }
        object.insert(key.clone(), Value::String(value.to_owned()));
    }
    if require_all {
        for key in ACCOUNT_KEYS {
            if !object.contains_key(key) {
                return Err(PmsError::Invalid(
                    "enter every control account for this hotel".into(),
                ));
            }
        }
    }
    Ok(Value::Object(object))
}

pub fn build_section_command(
    property_id: &str,
    property_version: i64,
    record_version: Option<i64>,
    intent: &SectionIntent,
) -> Result<Value, PmsError> {
    if matches!(intent.action, SectionAction::PropertyCreate { .. }) {
        if !property_id.is_empty() || property_version != 0 {
            return Err(bad("missing hotel version in PMS response"));
        }
    } else if !valid_id(property_id) || property_version < 1 {
        return Err(bad("missing hotel version in PMS response"));
    }
    if record_version.is_some_and(|version| version < 1) {
        return Err(bad("missing record version in PMS response"));
    }
    if !valid_command_key(&intent.key) {
        return Err(PmsError::Invalid(
            "this action could not start safely".into(),
        ));
    }
    if let Some(target) = intent.action.target_id() {
        if intent.target_id != target || !valid_id(target) {
            return Err(PmsError::Invalid("this action targets the wrong record".into()));
        }
    } else if !intent.target_id.is_empty() {
        return Err(PmsError::Invalid("this action targets the wrong record".into()));
    }
    let input = match &intent.action {
        SectionAction::TaskCreate { room_id, kind, date } => {
            if !TASK_KINDS.contains(&kind.as_str())
                && kind != "discrepancy"
            {
                return Err(PmsError::Invalid("choose a task type".into()));
            }
            if parse_day(date).is_none() {
                return Err(PmsError::Invalid("choose a valid work date".into()));
            }
            serde_json::json!({"roomId": room_id, "type": kind, "date": date})
        }
        SectionAction::TaskAssign { task_id, assignee_id, priority } => {
            if !valid_id(assignee_id) {
                return Err(PmsError::Invalid("choose a staff member".into()));
            }
            if !TASK_PRIORITIES.contains(&priority.as_str()) {
                return Err(PmsError::Invalid("choose a priority".into()));
            }
            serde_json::json!({"id": task_id, "assigneeId": assignee_id, "priority": priority})
        }
        SectionAction::TaskStart { task_id, checked, notes } => {
            serde_json::json!({
                "id": task_id,
                "checked": checked_list(checked)?,
                "notes": opt_notes(notes)?,
            })
        }
        SectionAction::TaskComplete { task_id, checked, notes } => {
            serde_json::json!({
                "id": task_id,
                "checked": checked_list(checked)?,
                "notes": opt_notes(notes)?,
            })
        }
        SectionAction::TaskInspect { task_id } => {
            serde_json::json!({"id": task_id})
        }
        SectionAction::MaintenanceOpen { room_id, from, to, reason } => {
            let reason = req_reason(reason, 1, "give a maintenance reason (up to 2000 characters)")?;
            let (Some(from_days), Some(to_days)) = (parse_day(from), parse_day(to)) else {
                return Err(PmsError::Invalid("choose valid maintenance dates".into()));
            };
            if from_days > to_days || to_days - from_days > 730 {
                return Err(PmsError::Invalid(
                    "maintenance dates must run forward for at most 730 days".into(),
                ));
            }
            serde_json::json!({"roomId": room_id, "from": from, "to": to, "reason": reason})
        }
        SectionAction::MaintenanceClose { block_id } => {
            serde_json::json!({"id": block_id})
        }
        SectionAction::NightStart => serde_json::json!({}),
        SectionAction::NightResume { night_id } => {
            serde_json::json!({"id": night_id})
        }
        SectionAction::ReservationCreate { guest_id, guest, source, business_date, rooms } => {
            let source = req_reason(source, 1, "choose a booking source")?;
            match (guest_id, guest) {
                (Some(id), None) => {
                    if !valid_id(id) {
                        return Err(PmsError::Invalid("choose a guest for this reservation".into()));
                    }
                }
                (None, Some(guest)) => {
                    let name = guest.name.trim();
                    let email = guest.email.trim();
                    let phone = guest.phone.trim();
                    if name.is_empty()
                        || name.chars().count() > 200
                        || email.chars().count() > 254
                        || !valid_email_ui(email)
                        || phone.is_empty()
                        || phone.chars().count() > 80
                    {
                        return Err(PmsError::Invalid(
                            "enter the new guest name, a valid email and a phone number".into(),
                        ));
                    }
                }
                _ => {
                    return Err(PmsError::Invalid(
                        "choose an existing guest or enter a new guest".into(),
                    ));
                }
            }
            if rooms.is_empty() || rooms.len() > 50 {
                return Err(PmsError::Invalid("add at least one room to this reservation".into()));
            }
            let Some(business) = parse_day(business_date) else {
                return Err(PmsError::Invalid("choose a valid business date".into()));
            };
            let mut lines = Vec::with_capacity(rooms.len());
            for line in rooms {
                if !valid_id(&line.type_id) || !valid_id(&line.rate_id) {
                    return Err(PmsError::Invalid("choose a room type and rate".into()));
                }
                let (Some(arrival), Some(departure)) =
                    (parse_day(&line.arrival), parse_day(&line.departure))
                else {
                    return Err(PmsError::Invalid("choose valid arrival and departure dates".into()));
                };
                if departure <= arrival || departure - arrival > 730 {
                    return Err(PmsError::Invalid(
                        "departure must be after arrival, within 730 nights".into(),
                    ));
                }
                if arrival < business {
                    return Err(PmsError::Invalid(
                        "arrival cannot be before the current business date".into(),
                    ));
                }
                if !(1..=50).contains(&line.adults) || !(1..=200).contains(&line.quantity) {
                    return Err(PmsError::Invalid("adults must be 1 to 50 and quantity 1 to 200".into()));
                }
                lines.push(serde_json::json!({
                    "typeId": line.type_id,
                    "rateId": line.rate_id,
                    "arrival": line.arrival,
                    "departure": line.departure,
                    "adults": line.adults,
                    "quantity": line.quantity,
                }));
            }
            let mut input = serde_json::json!({"source": source, "rooms": lines});
            if let Some(id) = guest_id {
                input["guestId"] = Value::from(id.as_str());
            }
            if let Some(guest) = guest {
                input["guest"] = serde_json::json!({
                    "name": guest.name.trim(),
                    "email": guest.email.trim(),
                    "phone": guest.phone.trim(),
                });
            }
            input
        }
        SectionAction::ReservationCancel { reservation_id, reason } => {
            let reason = req_reason(
                reason,
                3,
                "give a cancellation reason of at least 3 characters (up to 2000)",
            )?;
            let mut input = serde_json::json!({"id": reservation_id, "reason": reason, "fee": 0});
            if let Some(version) = record_version {
                input["expectedReservationVersion"] = Value::from(version);
            }
            input
        }
        SectionAction::ReservationNoShow { reservation_id, reason } => {
            let reason = req_reason(reason, 1, "give a no-show reason (up to 2000 characters)")?;
            let mut input = serde_json::json!({"id": reservation_id, "reason": reason, "fee": 0});
            if let Some(version) = record_version {
                input["expectedReservationVersion"] = Value::from(version);
            }
            input
        }
        SectionAction::BlockCreate {
            name,
            type_id,
            from,
            to,
            release_date,
            quantity,
        } => {
            let name = req_reason(name, 1, "enter the group block name (up to 2000 characters)")?;
            if !valid_id(type_id) {
                return Err(PmsError::Invalid(
                    "choose a room type for this group block".into(),
                ));
            }
            let (Some(from_days), Some(to_days), Some(release_days)) = (
                parse_day(from),
                parse_day(to),
                parse_day(release_date),
            ) else {
                return Err(PmsError::Invalid("choose valid group block dates".into()));
            };
            if to_days <= from_days {
                return Err(PmsError::Invalid(
                    "group block end must be after its start".into(),
                ));
            }
            if release_days > from_days {
                return Err(PmsError::Invalid(
                    "quota return date must be on or before the block start".into(),
                ));
            }
            if !(1..=1_000).contains(quantity) {
                return Err(PmsError::Invalid(
                    "enter a block quantity between 1 and 1000".into(),
                ));
            }
            serde_json::json!({
                "name": name,
                "typeId": type_id,
                "from": from,
                "to": to,
                "releaseDate": release_date,
                "quantity": quantity,
            })
        }
        SectionAction::BlockRelease { block_id } => {
            serde_json::json!({"id": block_id})
        }
        SectionAction::RoomSave {
            id,
            number,
            type_id,
            building,
            floor,
            active,
        } => {
            if id.as_deref().is_some_and(|value| !valid_id(value)) {
                return Err(PmsError::Invalid("choose a room for this update".into()));
            }
            let number = req_reason(number, 1, "enter the room number (up to 2000 characters)")?;
            if !valid_id(type_id) {
                return Err(PmsError::Invalid("choose a room type for this room".into()));
            }
            let building = opt_field(building, "building is too long (up to 2000 characters)")?;
            let floor = opt_field(floor, "floor is too long (up to 2000 characters)")?;
            let mut input = serde_json::json!({
                "number": number,
                "typeId": type_id,
                "building": building,
                "floor": floor,
                "active": active,
            });
            if let Some(id) = id {
                input["id"] = Value::from(id.as_str());
            }
            input
        }
        SectionAction::RoomDnd { room_id, dnd } => {
            serde_json::json!({"id": room_id, "dnd": dnd})
        }
        SectionAction::RoomObserve { room_id, occupied } => {
            serde_json::json!({"id": room_id, "occupied": occupied})
        }
        SectionAction::RoomTypeSave {
            id,
            name,
            capacity,
            amenities,
        } => {
            if id.as_deref().is_some_and(|value| !valid_id(value)) {
                return Err(PmsError::Invalid("choose a room type for this update".into()));
            }
            let name = req_reason(name, 1, "enter the room type name (up to 2000 characters)")?;
            if !(1..=50).contains(capacity) {
                return Err(PmsError::Invalid(
                    "enter a capacity between 1 and 50 guests".into(),
                ));
            }
            let amenities = opt_field(amenities, "amenities are too long (up to 2000 characters)")?;
            let mut input = serde_json::json!({
                "name": name,
                "capacity": capacity,
                "amenities": amenities,
            });
            if let Some(id) = id {
                input["id"] = Value::from(id.as_str());
            }
            input
        }
        SectionAction::RateSave {
            id,
            name,
            type_id,
            from,
            to,
            price_minor,
            extra_adult_minor,
            included_guests,
            min_nights,
            max_nights,
            stop_sell,
            closed_arrival,
            closed_departure,
            market,
            party_id,
            package,
            active,
        } => {
            if id.as_deref().is_some_and(|value| !valid_id(value)) {
                return Err(PmsError::Invalid("choose a rate for this update".into()));
            }
            let name = req_reason(name, 1, "enter the rate name (up to 2000 characters)")?;
            if !valid_id(type_id) {
                return Err(PmsError::Invalid("choose a room type for this rate".into()));
            }
            let from_day = parse_day(from).ok_or_else(|| {
                PmsError::Invalid("choose a valid rate start date".into())
            })?;
            let to_day =
                parse_day(to).ok_or_else(|| PmsError::Invalid("choose a valid rate end date".into()))?;
            if to_day < from_day {
                return Err(PmsError::Invalid(
                    "the rate end date is before the start date".into(),
                ));
            }
            if !(1..=MAX_LATE_FEE_MINOR).contains(price_minor) {
                return Err(PmsError::Invalid("enter a nightly price above zero".into()));
            }
            if !(0..=MAX_LATE_FEE_MINOR).contains(extra_adult_minor) {
                return Err(PmsError::Invalid(
                    "extra adult charge must be zero or more".into(),
                ));
            }
            if !(1..=50).contains(included_guests) {
                return Err(PmsError::Invalid(
                    "included guests must be between 1 and 50".into(),
                ));
            }
            if !(1..=730).contains(min_nights) || !(1..=730).contains(max_nights) {
                return Err(PmsError::Invalid(
                    "minimum and maximum nights must be between 1 and 730".into(),
                ));
            }
            if max_nights < min_nights {
                return Err(PmsError::Invalid(
                    "maximum nights is below minimum nights".into(),
                ));
            }
            if !RATE_MARKETS.contains(&market.as_str()) {
                return Err(PmsError::Invalid("choose a rate market".into()));
            }
            let party_id = opt_field(party_id, "party is too long (up to 2000 characters)")?;
            let package = opt_field(package, "package is too long (up to 2000 characters)")?;
            let mut input = serde_json::json!({
                "name": name,
                "typeId": type_id,
                "from": from,
                "to": to,
                "price": price_minor,
                "extraAdult": extra_adult_minor,
                "includedGuests": included_guests,
                "minNights": min_nights,
                "maxNights": max_nights,
                "stopSell": stop_sell,
                "closedArrival": closed_arrival,
                "closedDeparture": closed_departure,
                "market": market,
                "partyId": party_id,
                "package": package,
                "active": active,
            });
            if let Some(id) = id {
                input["id"] = Value::from(id.as_str());
            }
            input
        }
        SectionAction::RateCalendar {
            id,
            from,
            to,
            price_minor,
            stop_sell,
            closed_arrival,
            closed_departure,
        } => {
            let from_day = parse_day(from).ok_or_else(|| {
                PmsError::Invalid("choose a valid calendar start date".into())
            })?;
            let to_day = parse_day(to)
                .ok_or_else(|| PmsError::Invalid("choose a valid calendar end date".into()))?;
            if to_day < from_day {
                return Err(PmsError::Invalid(
                    "the calendar end date is before the start date".into(),
                ));
            }
            if to_day - from_day + 1 > 730 {
                return Err(PmsError::Invalid(
                    "a calendar change covers at most 730 days".into(),
                ));
            }
            if !(1..=MAX_LATE_FEE_MINOR).contains(price_minor) {
                return Err(PmsError::Invalid("enter a nightly price above zero".into()));
            }
            serde_json::json!({
                "id": id,
                "from": from,
                "to": to,
                "price": price_minor,
                "stopSell": stop_sell,
                "closedArrival": closed_arrival,
                "closedDeparture": closed_departure,
            })
        }
        SectionAction::ChargeAdd { account_id, price_minor, description } => {
            if !(1..=MAX_LATE_FEE_MINOR).contains(price_minor) {
                return Err(PmsError::Invalid("enter a charge amount above zero".into()));
            }
            let description =
                req_reason(description, 1, "describe this charge (up to 2000 characters)")?;
            serde_json::json!({
                "guestAccountId": account_id,
                "price": price_minor,
                "description": description,
            })
        }
        SectionAction::PaymentReceive { account_id, amount_minor, method, reference, shift_id }
        | SectionAction::PaymentDeposit { account_id, amount_minor, method, reference, shift_id } => {
            if !(1..=MAX_LATE_FEE_MINOR).contains(amount_minor) {
                return Err(PmsError::Invalid("enter a payment amount above zero".into()));
            }
            if !PAYMENT_METHODS.contains(&method.as_str()) {
                return Err(PmsError::Invalid("choose how the guest paid".into()));
            }
            if !valid_id(shift_id) {
                return Err(PmsError::Invalid("choose your open cashier shift".into()));
            }
            let reference = opt_field(reference, "reference is too long (up to 2000 characters)")?;
            if method != "cash" && reference.is_empty() {
                return Err(PmsError::Invalid("enter the transfer or EDC reference".into()));
            }
            serde_json::json!({
                "guestAccountId": account_id,
                "amount": amount_minor,
                "method": method,
                "reference": reference,
                "shiftId": shift_id,
            })
        }
        SectionAction::PaymentApplyDeposit { account_id, amount_minor, reason } => {
            if !(1..=MAX_LATE_FEE_MINOR).contains(amount_minor) {
                return Err(PmsError::Invalid("enter an amount above zero to apply".into()));
            }
            let reason = req_reason(reason, 1, "give a reason for applying the deposit (up to 2000 characters)")?;
            serde_json::json!({
                "guestAccountId": account_id,
                "amount": amount_minor,
                "reason": reason,
            })
        }
        SectionAction::PaymentTransferRequest { account_id, shift_id, amount_minor, reference, kind } => {
            if !(1..=MAX_LATE_FEE_MINOR).contains(amount_minor) {
                return Err(PmsError::Invalid("enter a transfer amount above zero".into()));
            }
            if !valid_id(shift_id) {
                return Err(PmsError::Invalid("choose your open cashier shift".into()));
            }
            if !TRANSFER_KINDS.contains(&kind.as_str()) {
                return Err(PmsError::Invalid(
                    "choose whether this transfer pays the bill or a deposit".into(),
                ));
            }
            let reference = req_reason(reference, 2, "enter the bank reference (2 to 150 characters)")?;
            if reference.chars().count() > 150 {
                return Err(PmsError::Invalid(
                    "enter the bank reference (2 to 150 characters)".into(),
                ));
            }
            serde_json::json!({
                "guestAccountId": account_id,
                "shiftId": shift_id,
                "amount": amount_minor,
                "reference": reference,
                "kind": kind,
            })
        }
        SectionAction::PaymentTransferCancel { transfer_id, expected_version } => {
            if !valid_id(transfer_id) {
                return Err(PmsError::Invalid("choose a transfer to cancel".into()));
            }
            if *expected_version < 1 {
                return Err(PmsError::Invalid(
                    "reload this transfer request before cancelling".into(),
                ));
            }
            serde_json::json!({
                "id": transfer_id,
                "expectedTransferVersion": expected_version,
            })
        }
        SectionAction::PaymentTransferVerify {
            transfer_id,
            expected_version,
            bank_transaction_id,
            bank_version,
        } => {
            if !valid_id(transfer_id) {
                return Err(PmsError::Invalid("choose a transfer to verify".into()));
            }
            if *expected_version < 1 {
                return Err(PmsError::Invalid(
                    "reload this transfer request before verifying".into(),
                ));
            }
            if !valid_id(bank_transaction_id) {
                return Err(PmsError::Invalid("choose the matching bank transaction".into()));
            }
            if *bank_version < 1 {
                return Err(PmsError::Invalid(
                    "reload this bank transaction before verifying".into(),
                ));
            }
            serde_json::json!({
                "id": transfer_id,
                "expectedTransferVersion": expected_version,
                "bankTransactionId": bank_transaction_id,
                "bankVersion": bank_version,
            })
        }
        SectionAction::OtaSettle {
            account_id,
            gross_minor,
            commission_minor,
            fees_minor,
            reference,
            shift_id,
        } => {
            if !(1..=MAX_LATE_FEE_MINOR).contains(gross_minor) {
                return Err(PmsError::Invalid(
                    "enter the receivable settled above zero".into(),
                ));
            }
            if !(0..=MAX_LATE_FEE_MINOR).contains(commission_minor)
                || !(0..=MAX_LATE_FEE_MINOR).contains(fees_minor)
            {
                return Err(PmsError::Invalid(
                    "commission and fees must be zero or more".into(),
                ));
            }
            if commission_minor.checked_add(*fees_minor).is_none_or(|kept| kept >= *gross_minor) {
                return Err(PmsError::Invalid(
                    "commission and fees must be less than the receivable settled".into(),
                ));
            }
            if !valid_id(shift_id) {
                return Err(PmsError::Invalid("choose your open cashier shift".into()));
            }
            let reference = req_reason(
                reference,
                1,
                "enter the OTA or company remittance reference (up to 2000 characters)",
            )?;
            serde_json::json!({
                "guestAccountId": account_id,
                "gross": gross_minor,
                "commission": commission_minor,
                "fees": fees_minor,
                "reference": reference,
                "shiftId": shift_id,
            })
        }
        SectionAction::RefundRequest { account_id, amount_minor, pocket, reason } => {
            if !(1..=MAX_LATE_FEE_MINOR).contains(amount_minor) {
                return Err(PmsError::Invalid("enter a refund amount above zero".into()));
            }
            if !REFUND_POCKETS.contains(&pocket.as_str()) {
                return Err(PmsError::Invalid("choose the advance or deposit fund".into()));
            }
            let reason = req_reason(reason, 1, "give a reason for this refund (up to 2000 characters)")?;
            serde_json::json!({
                "guestAccountId": account_id,
                "amount": amount_minor,
                "pocket": pocket,
                "reason": reason,
            })
        }
        SectionAction::RefundApprove { refund_id } | SectionAction::RefundReject { refund_id } => {
            serde_json::json!({"id": refund_id})
        }
        SectionAction::RefundPay { refund_id, method, reference, shift_id } => {
            if !PAYMENT_METHODS.contains(&method.as_str()) {
                return Err(PmsError::Invalid("choose how the refund was paid".into()));
            }
            if !valid_id(shift_id) {
                return Err(PmsError::Invalid("choose your open cashier shift".into()));
            }
            let reference = opt_field(reference, "reference is too long (up to 2000 characters)")?;
            if method != "cash" && reference.is_empty() {
                return Err(PmsError::Invalid("enter the transfer or EDC reference".into()));
            }
            serde_json::json!({
                "id": refund_id,
                "method": method,
                "reference": reference,
                "shiftId": shift_id,
            })
        }
        SectionAction::GuestAccountCreate { guest_id, reservation_id, name } => {
            if !valid_id(guest_id) {
                return Err(PmsError::Invalid("choose a guest for this guest account".into()));
            }
            let reservation_id = reservation_id.trim();
            if !reservation_id.is_empty() && !valid_id(reservation_id) {
                return Err(PmsError::Invalid("choose a valid booking for this guest account".into()));
            }
            let name = req_reason(name, 1, "enter the guest account name (up to 2000 characters)")?;
            serde_json::json!({
                "guestId": guest_id,
                "reservationId": reservation_id,
                "name": name,
            })
        }
        SectionAction::GuestAccountUpdate { account_id, name } => {
            let name = req_reason(name, 1, "enter the guest account name (up to 2000 characters)")?;
            serde_json::json!({"accountId": account_id, "name": name})
        }
        SectionAction::GuestAccountTransfer { account_id, entry_id, to_account_id, reason } => {
            if !valid_id(entry_id) {
                return Err(PmsError::Invalid("choose an expense item to move".into()));
            }
            if !valid_id(to_account_id) {
                return Err(PmsError::Invalid("choose the destination guest account".into()));
            }
            if to_account_id == account_id {
                return Err(PmsError::Invalid("choose a different destination guest account".into()));
            }
            let reason = req_reason(reason, 1, "give a reason for moving this charge (up to 2000 characters)")?;
            serde_json::json!({
                "entryId": entry_id,
                "toGuestAccountId": to_account_id,
                "reason": reason,
            })
        }
        SectionAction::GuestAccountClose { account_id } => {
            serde_json::json!({"id": account_id})
        }
        SectionAction::GuestAccountMerge { account_id, to_account_id } => {
            if !valid_id(to_account_id) {
                return Err(PmsError::Invalid("choose the guest account to merge into".into()));
            }
            if to_account_id == account_id {
                return Err(PmsError::Invalid("choose a different guest account to merge into".into()));
            }
            serde_json::json!({"id": account_id, "toGuestAccountId": to_account_id})
        }
        SectionAction::ShiftOpen { name, opening_minor } => {
            let name = req_reason(name, 1, "give the shift a name (up to 2000 characters)")?;
            if !(0..=MAX_LATE_FEE_MINOR).contains(opening_minor) {
                return Err(PmsError::Invalid(
                    "opening float must be zero or more".into(),
                ));
            }
            serde_json::json!({"name": name, "opening": opening_minor})
        }
        SectionAction::CashMove { shift_id, amount_minor, reason } => {
            if *amount_minor == 0 || amount_minor.unsigned_abs() > MAX_CASH_MOVE_MINOR as u64 {
                return Err(PmsError::Invalid(
                    "enter a cash movement amount other than zero".into(),
                ));
            }
            let reason = req_reason(reason, 1, "give a reason for this cash movement (up to 2000 characters)")?;
            serde_json::json!({"shiftId": shift_id, "amount": amount_minor, "reason": reason})
        }
        SectionAction::ShiftClose { shift_id, counted_minor, handover } => {
            if !(0..=MAX_LATE_FEE_MINOR).contains(counted_minor) {
                return Err(PmsError::Invalid(
                    "counted cash must be zero or more".into(),
                ));
            }
            let handover = opt_notes(handover)?;
            serde_json::json!({"id": shift_id, "counted": counted_minor, "handover": handover})
        }
        SectionAction::ShiftReview { shift_id } => {
            serde_json::json!({"id": shift_id})
        }
        SectionAction::CreditRequest { party_id, limit_minor, terms } => {
            if !valid_id(party_id) {
                return Err(PmsError::Invalid("choose a customer for this credit".into()));
            }
            if !(1..=MAX_CREDIT_LIMIT_MINOR).contains(limit_minor) {
                return Err(PmsError::Invalid(
                    "credit limit must be above zero".into(),
                ));
            }
            if !(1..=365).contains(terms) {
                return Err(PmsError::Invalid(
                    "credit terms must be between 1 and 365 days".into(),
                ));
            }
            serde_json::json!({"partyId": party_id, "limit": limit_minor, "terms": terms})
        }
        SectionAction::CreditApprove { credit_id } => {
            serde_json::json!({"id": credit_id})
        }
        SectionAction::CreditReject { credit_id } => {
            serde_json::json!({"id": credit_id})
        }
        SectionAction::GuestAccountCredit { account_id, credit_id } => {
            if !valid_id(credit_id) {
                return Err(PmsError::Invalid("choose an approved credit".into()));
            }
            serde_json::json!({"id": account_id, "creditId": credit_id})
        }
        SectionAction::GuestAccountAdjustment {
            account_id,
            original_entry_id,
            description,
            net_minor,
            service_minor,
            tax_minor,
            total_minor,
        } => {
            let description =
                req_reason(description, 1, "describe this adjustment (up to 2000 characters)")?;
            let original = match original_entry_id {
                Some(original) if valid_id(original) => Some(original.as_str()),
                Some(_) => {
                    return Err(PmsError::Invalid("choose a valid entry to reverse".into()));
                }
                None => None,
            };
            let bounded = |value: &i64| value.unsigned_abs() <= MAX_ADJUSTMENT_MINOR.unsigned_abs();
            if !bounded(net_minor)
                || !bounded(service_minor)
                || !bounded(tax_minor)
                || !bounded(total_minor)
            {
                return Err(PmsError::Invalid(
                    "adjustment amounts are outside the allowed range".into(),
                ));
            }
            let summed = net_minor
                .checked_add(*service_minor)
                .and_then(|sum| sum.checked_add(*tax_minor));
            if summed != Some(*total_minor) {
                return Err(PmsError::Invalid(
                    "net, service and tax must add up to the total".into(),
                ));
            }
            if *total_minor == 0 {
                return Err(PmsError::Invalid(
                    "enter an adjustment above or below zero".into(),
                ));
            }
            let mut input = serde_json::json!({
                "guestAccountId": account_id,
                "description": description,
                "net": net_minor,
                "service": service_minor,
                "tax": tax_minor,
                "total": total_minor,
            });
            if let Some(original) = original {
                input["originalEntryId"] = serde_json::json!(original);
            }
            input
        }
        SectionAction::ChargeCorrectionRequest { entry_id, reason } => {
            if !valid_id(entry_id) {
                return Err(PmsError::Invalid("choose a charge to correct".into()));
            }
            let reason = req_reason(
                reason,
                3,
                "give a correction reason of at least 3 characters (up to 2000 characters)",
            )?;
            serde_json::json!({"id": entry_id, "reason": reason})
        }
        SectionAction::ChargeCorrectionReview {
            correction_id,
            expected_version,
            approve,
            reason,
        } => {
            if !valid_id(correction_id) {
                return Err(PmsError::Invalid("choose a correction to review".into()));
            }
            if *expected_version < 1 {
                return Err(PmsError::Invalid(
                    "reload this correction request before deciding".into(),
                ));
            }
            let reason = req_reason(
                reason,
                3,
                "give a review reason of at least 3 characters (up to 2000 characters)",
            )?;
            serde_json::json!({
                "id": correction_id,
                "expectedVersion": expected_version,
                "action": if *approve { "approve" } else { "reject" },
                "reason": reason,
            })
        }
        SectionAction::GuestSave {
            id,
            name,
            email,
            phone,
            nationality,
            document_ref,
            notes,
            preferred_language,
            room_preference,
        } => {
            if id.as_deref().is_some_and(|value| !valid_id(value)) {
                return Err(PmsError::Invalid("choose a guest for this update".into()));
            }
            let name = req_reason(name, 1, "enter the guest name (up to 2000 characters)")?;
            let email = email.trim();
            if !email.is_empty() && (email.chars().count() > 254 || !valid_email_ui(email)) {
                return Err(PmsError::Invalid(
                    "enter a valid email or leave it empty".into(),
                ));
            }
            let phone = opt_field(phone, "phone is too long (up to 2000 characters)")?;
            let nationality =
                opt_field(nationality, "nationality is too long (up to 2000 characters)")?;
            let document_ref =
                opt_field(document_ref, "document reference is too long (up to 2000 characters)")?;
            let notes = opt_field(notes, "notes are too long (up to 2000 characters)")?;
            let language = match preferred_language {
                Some(value) => {
                    let value = value.trim();
                    if value.chars().count() > 40 {
                        return Err(PmsError::Invalid(
                            "preferred language is too long (up to 40 characters)".into(),
                        ));
                    }
                    if value.is_empty() {
                        None
                    } else {
                        Some(value.to_owned())
                    }
                }
                None => None,
            };
            let room = match room_preference {
                Some(value) => {
                    let value = value.trim();
                    if value.chars().count() > 200 {
                        return Err(PmsError::Invalid(
                            "room preference is too long (up to 200 characters)".into(),
                        ));
                    }
                    if value.is_empty() {
                        None
                    } else {
                        Some(value.to_owned())
                    }
                }
                None => None,
            };
            let mut input = serde_json::json!({
                "name": name,
                "email": email,
                "phone": phone,
                "nationality": nationality,
                "documentRef": document_ref,
                "notes": notes,
            });
            if let Some(id) = id {
                input["id"] = Value::from(id.as_str());
            }
            if let Some(language) = language {
                input["preferredLanguage"] = Value::from(language);
            }
            if let Some(room) = room {
                input["roomPreference"] = Value::from(room);
            }
            input
        }
        SectionAction::ServiceRequest {
            guest_id,
            request_id,
            text,
            state,
        } => {
            if request_id.as_deref().is_some_and(|value| !valid_id(value)) {
                return Err(PmsError::Invalid(
                    "choose an open service request to update".into(),
                ));
            }
            let text = text.trim();
            if text.is_empty() || text.chars().count() > 500 {
                return Err(PmsError::Invalid(
                    "enter a service request (up to 500 characters)".into(),
                ));
            }
            if !SERVICE_STATES.contains(&state.as_str()) {
                return Err(PmsError::Invalid("choose a service request state".into()));
            }
            if request_id.is_none() && state != "open" {
                return Err(PmsError::Invalid("new service requests start open".into()));
            }
            let mut input = serde_json::json!({
                "guestId": guest_id,
                "text": text,
                "state": state,
            });
            if let Some(request_id) = request_id {
                input["requestId"] = Value::from(request_id.as_str());
            }
            input
        }
        SectionAction::ItemSave {
            id,
            name,
            kind,
            product_id,
            warehouse_id,
            price_minor,
        } => {
            if id.as_deref().is_some_and(|value| !valid_id(value)) {
                return Err(PmsError::Invalid("choose an item for this update".into()));
            }
            let name = req_reason(name, 1, "enter the item name (up to 2000 characters)")?;
            if !ITEM_KINDS.contains(&kind.as_str()) {
                return Err(PmsError::Invalid("choose an item type".into()));
            }
            if !valid_id(product_id) {
                return Err(PmsError::Invalid("enter the linked product".into()));
            }
            if !valid_id(warehouse_id) {
                return Err(PmsError::Invalid("enter the warehouse".into()));
            }
            if !(0..=MAX_LATE_FEE_MINOR).contains(price_minor) {
                return Err(PmsError::Invalid("item price must be zero or more".into()));
            }
            let mut input = serde_json::json!({
                "name": name,
                "kind": kind,
                "productId": product_id,
                "warehouseId": warehouse_id,
                "price": price_minor,
            });
            if let Some(id) = id {
                input["id"] = Value::from(id.as_str());
            }
            input
        }
        SectionAction::MinibarCharge {
            item_id,
            quantity,
            room_id,
            guest_account_id,
            reason,
        } => movement_input(item_id, *quantity, room_id, guest_account_id, reason, false, true)?,
        SectionAction::SupplyConsume {
            item_id,
            quantity,
            room_id,
            guest_account_id,
            reason,
        } => movement_input(item_id, *quantity, room_id, guest_account_id, reason, false, false)?,
        SectionAction::LinenReceive {
            item_id,
            quantity,
            room_id,
            guest_account_id,
            reason,
        } => movement_input(item_id, *quantity, room_id, guest_account_id, reason, false, false)?,
        SectionAction::LinenIssue {
            item_id,
            quantity,
            room_id,
            guest_account_id,
            reason,
        } => movement_input(item_id, *quantity, room_id, guest_account_id, reason, false, false)?,
        SectionAction::LinenReturn {
            item_id,
            quantity,
            room_id,
            guest_account_id,
            reason,
        } => movement_input(item_id, *quantity, room_id, guest_account_id, reason, false, false)?,
        SectionAction::LinenWash {
            item_id,
            quantity,
            room_id,
            guest_account_id,
            reason,
        } => movement_input(item_id, *quantity, room_id, guest_account_id, reason, false, false)?,
        SectionAction::LinenClean {
            item_id,
            quantity,
            room_id,
            guest_account_id,
            reason,
        } => movement_input(item_id, *quantity, room_id, guest_account_id, reason, false, false)?,
        SectionAction::LinenLoss {
            item_id,
            quantity,
            room_id,
            guest_account_id,
            reason,
        } => movement_input(item_id, *quantity, room_id, guest_account_id, reason, true, false)?,
        SectionAction::LostSave {
            id,
            description,
            room_id,
            guest_id,
            location,
            notes,
            found_date,
        } => {
            if id.as_deref().is_some_and(|value| !valid_id(value)) {
                return Err(PmsError::Invalid("choose a lost property record to update".into()));
            }
            let description =
                req_reason(description, 1, "describe the lost property (up to 2000 characters)")?;
            if !valid_id(room_id) {
                return Err(PmsError::Invalid("choose a room for this lost property".into()));
            }
            let guest_id = opt_field(guest_id, "guest is too long (up to 2000 characters)")?;
            let location =
                req_reason(location, 1, "say where it was found (up to 2000 characters)")?;
            let notes = opt_notes(notes)?;
            if parse_day(found_date).is_none() {
                return Err(PmsError::Invalid("choose a valid found date".into()));
            }
            let mut input = serde_json::json!({
                "description": description,
                "roomId": room_id,
                "guestId": guest_id,
                "location": location,
                "notes": notes,
                "foundDate": found_date,
            });
            if let Some(id) = id {
                input["id"] = Value::from(id.as_str());
            }
            input
        }
        SectionAction::LostRelease { id, state, notes } => {
            if !LOST_RELEASE_STATES.contains(&state.as_str()) {
                return Err(PmsError::Invalid("choose how this item is released".into()));
            }
            let notes =
                req_reason(notes, 1, "give release notes (up to 2000 characters)")?;
            serde_json::json!({"id": id, "state": state, "notes": notes})
        }
        SectionAction::PropertyCreate {
            name,
            branch_id,
            business_date,
        } => {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 200 {
                return Err(PmsError::Invalid(
                    "enter the hotel name (up to 200 characters)".into(),
                ));
            }
            if !valid_id(branch_id) {
                return Err(PmsError::Invalid("choose a branch for this hotel".into()));
            }
            if parse_day(business_date).is_none() {
                return Err(PmsError::Invalid("choose a valid business date".into()));
            }
            serde_json::json!({
                "name": name,
                "branchId": branch_id,
                "businessDate": business_date,
            })
        }
        SectionAction::PropertySave {
            name,
            country,
            timezone,
            check_in,
            check_out,
            cancellation_policy,
        } => {
            let name = req_reason(name, 1, "enter the hotel name (up to 2000 characters)")?;
            if country.chars().count() != 2 {
                return Err(PmsError::Invalid(
                    "enter the two-letter country code".into(),
                ));
            }
            let timezone =
                req_reason(timezone, 1, "enter the hotel timezone (up to 2000 characters)")?;
            if !valid_hh_mm(check_in) || !valid_hh_mm(check_out) {
                return Err(PmsError::Invalid(
                    "enter check-in and check-out times like 14:00".into(),
                ));
            }
            let cancellation_policy = cancellation_policy.trim();
            if cancellation_policy.chars().count() > 2000 {
                return Err(PmsError::Invalid(
                    "cancellation policy is too long (up to 2000 characters)".into(),
                ));
            }
            serde_json::json!({
                "name": name,
                "country": country,
                "timezone": timezone,
                "checkIn": check_in,
                "checkOut": check_out,
                "cancellationPolicy": cancellation_policy,
            })
        }
        SectionAction::PropertyEnable => serde_json::json!({}),
        SectionAction::AccountingSave {
            chart_id,
            accounts,
            tax_bps,
            service_bps,
            tax_inclusive,
            advance_tax,
        } => {
            if !valid_id(chart_id) {
                return Err(PmsError::Invalid("choose the finance chart".into()));
            }
            if !valid_bps(*tax_bps) || !valid_bps(*service_bps) {
                return Err(PmsError::Invalid(
                    "tax and service must be between 0 and 10000 basis points".into(),
                ));
            }
            serde_json::json!({
                "chartId": chart_id,
                "accounts": accounting_accounts(accounts, true)?,
                "taxBps": tax_bps,
                "serviceBps": service_bps,
                "taxInclusive": tax_inclusive,
                "advanceTax": advance_tax,
            })
        }
        SectionAction::AccountingApprove => serde_json::json!({}),
        SectionAction::AccountingBootstrap {
            chart_id,
            accounts,
            tax_bps,
            service_bps,
            tax_inclusive,
            advance_tax,
            finance_reviewed,
        } => {
            if !valid_id(chart_id) {
                return Err(PmsError::Invalid("choose the finance chart".into()));
            }
            if !finance_reviewed {
                return Err(PmsError::Invalid(
                    "finance must review the chart before preparing accounting".into(),
                ));
            }
            if !valid_bps(*tax_bps) || !valid_bps(*service_bps) {
                return Err(PmsError::Invalid(
                    "tax and service must be between 0 and 10000 basis points".into(),
                ));
            }
            serde_json::json!({
                "chartId": chart_id,
                "accounts": accounting_accounts(accounts, false)?,
                "taxBps": tax_bps,
                "serviceBps": service_bps,
                "taxInclusive": tax_inclusive,
                "advanceTax": advance_tax,
                "financeReviewed": finance_reviewed,
            })
        }
        SectionAction::BookingFeesPrepare { account } => {
            if !valid_id(account) {
                return Err(PmsError::Invalid(
                    "choose a separate cancellation revenue account".into(),
                ));
            }
            serde_json::json!({"account": account})
        }
        SectionAction::BookingFeesApprove => serde_json::json!({}),
        SectionAction::OnlineAccountingPrepare {
            refund_payable,
            unallocated,
        } => {
            if !valid_id(refund_payable) || !valid_id(unallocated) {
                return Err(PmsError::Invalid(
                    "choose refund payable and unallocated accounts".into(),
                ));
            }
            if refund_payable == unallocated {
                return Err(PmsError::Invalid(
                    "use distinct liability accounts for refunds and unallocated receipts".into(),
                ));
            }
            serde_json::json!({
                "refundPayable": refund_payable,
                "unallocated": unallocated,
            })
        }
        SectionAction::OnlineAccountingApprove => serde_json::json!({}),
        SectionAction::BookingSave {
            published,
            description,
            address,
            contact_email,
            contact_phone,
            cancellation_days,
            cancellation_time,
            images,
            room_content,
            rate_ids,
        } => {
            let description = description.trim();
            if description.is_empty() || description.chars().count() > 3000 {
                return Err(PmsError::Invalid(
                    "enter the hotel introduction (up to 3000 characters)".into(),
                ));
            }
            let description = description.to_owned();
            let address = req_reason(address, 1, "enter the public address (up to 500 characters)")?;
            if address.chars().count() > 500 {
                return Err(PmsError::Invalid(
                    "the public address is too long (up to 500 characters)".into(),
                ));
            }
            if contact_email.chars().count() > 254 || !valid_email_ui(contact_email) {
                return Err(PmsError::Invalid(
                    "enter a valid guest contact email".into(),
                ));
            }
            let contact_phone =
                req_reason(contact_phone, 1, "enter the guest contact phone (up to 80 characters)")?;
            if contact_phone.chars().count() > 80 {
                return Err(PmsError::Invalid(
                    "the guest contact phone is too long (up to 80 characters)".into(),
                ));
            }
            if !(0..=365).contains(cancellation_days) {
                return Err(PmsError::Invalid(
                    "free cancellation days must be between 0 and 365".into(),
                ));
            }
            if !valid_cancellation_time(cancellation_time) {
                return Err(PmsError::Invalid(
                    "enter the cancellation deadline like 18:00".into(),
                ));
            }
            if room_content.len() > 200 {
                return Err(PmsError::Invalid(
                    "at most 200 room descriptions can be saved here".into(),
                ));
            }
            let mut rooms = Vec::with_capacity(room_content.len());
            for room in room_content {
                if !valid_id(&room.type_id) {
                    return Err(PmsError::Invalid(
                        "choose a room type for every room description".into(),
                    ));
                }
                let room_description = req_reason(
                    &room.description,
                    1,
                    "describe every saved room for guests (up to 2000 characters)",
                )?;
                if room_description.chars().count() > 2000 {
                    return Err(PmsError::Invalid(
                        "a room description is too long (up to 2000 characters)".into(),
                    ));
                }
                let beds = match &room.beds {
                    None => None,
                    Some(value) => {
                        let value = value.trim();
                        if value.chars().count() > 200 {
                            return Err(PmsError::Invalid(
                                "bed configuration is too long (up to 200 characters)".into(),
                            ));
                        }
                        Some(value.to_owned())
                    }
                };
                if let Some(size) = room.size_sqm {
                    if !size.is_finite() || size <= 0.0 || size > 10_000.0 {
                        return Err(PmsError::Invalid(
                            "room size must be above zero and at most 10000 square metres".into(),
                        ));
                    }
                }
                let amenities = match &room.amenities {
                    None => None,
                    Some(value) => {
                        let value = value.trim();
                        if value.chars().count() > 2000 {
                            return Err(PmsError::Invalid(
                                "amenities are too long (up to 2000 characters)".into(),
                            ));
                        }
                        Some(value.to_owned())
                    }
                };
                let mut entry = serde_json::json!({
                    "typeId": room.type_id,
                    "description": room_description,
                    "images": booking_images(&room.images)?,
                });
                if let Some(beds) = beds {
                    entry["beds"] = Value::from(beds.as_str());
                }
                if let Some(size) = room.size_sqm {
                    entry["sizeSqm"] = serde_json::Number::from_f64(size)
                        .map(Value::Number)
                        .unwrap_or(Value::Null);
                }
                if let Some(amenities) = amenities {
                    entry["amenities"] = Value::from(amenities.as_str());
                }
                rooms.push(entry);
            }
            if rate_ids.len() > 200 || rate_ids.iter().any(|id| !valid_id(id)) {
                return Err(PmsError::Invalid(
                    "choose public rates from this hotel".into(),
                ));
            }
            serde_json::json!({
                "published": published,
                "description": description,
                "address": address,
                "contactEmail": contact_email,
                "contactPhone": contact_phone,
                "cancellationDays": cancellation_days,
                "cancellationTime": cancellation_time,
                "images": booking_images(images)?,
                "roomContent": rooms,
                "rateIds": rate_ids,
            })
        }
        SectionAction::BookingRetryEmail { email_id } => {
            if !valid_id(email_id) {
                return Err(PmsError::Invalid(
                    "choose a failed booking email to retry".into(),
                ));
            }
            serde_json::json!({"id": email_id})
        }
    };
    Ok(serde_json::json!({
        "operation": intent.action.operation(),
        "propertyId": property_id,
        "expectedVersion": property_version,
        "input": input,
    }))
}

fn imp_req_text(row: &Value, field: &str, what: &str) -> Result<String, PmsError> {
    row.get(field)
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(|| bad(&format!("missing {what} {field} in PMS response")))
}

fn imp_req_int(row: &Value, field: &str, what: &str) -> Result<i64, PmsError> {
    row.get(field)
        .and_then(Value::as_i64)
        .ok_or_else(|| bad(&format!("missing {what} {field} in PMS response")))
}

fn import_report_of(value: &Value) -> Result<ImportReport, PmsError> {
    let errors_raw = value
        .get("errors")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing import report errors in PMS response"))?;
    let mut errors = Vec::new();
    for row in errors_raw {
        errors.push(ImportReportError {
            row: imp_req_text(row, "row", "import report error")?,
            code: imp_req_text(row, "code", "import report error")?,
            message: imp_req_text(row, "message", "import report error")?,
        });
    }
    let counts_raw = value
        .get("counts")
        .ok_or_else(|| bad("missing import report counts in PMS response"))?;
    let counts = ImportCounts {
        room_types: imp_req_int(counts_raw, "roomTypes", "import counts")?,
        rooms: imp_req_int(counts_raw, "rooms", "import counts")?,
        rates: imp_req_int(counts_raw, "rates", "import counts")?,
        guests: imp_req_int(counts_raw, "guests", "import counts")?,
        reservations: imp_req_int(counts_raw, "reservations", "import counts")?,
    };
    let totals_raw = value
        .get("totals")
        .ok_or_else(|| bad("missing import report totals in PMS response"))?;
    let totals = ImportTotals {
        due: imp_req_int(totals_raw, "due", "import totals")?,
        advance: imp_req_int(totals_raw, "advance", "import totals")?,
        advance_tax: imp_req_int(totals_raw, "advanceTax", "import totals")?,
        deposit: imp_req_int(totals_raw, "deposit", "import totals")?,
    };
    let can_approve = value
        .get("canApprove")
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing import report canApprove in PMS response"))?;
    Ok(ImportReport {
        errors,
        counts,
        totals,
        can_approve,
    })
}

fn import_batch_of(row: &Value) -> Result<ImportBatch, PmsError> {
    let opt_text = |field: &str| -> Result<Option<String>, PmsError> {
        match row.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(value)) => Ok(Some(value.clone())),
            _ => Err(bad(&format!("malformed import batch {field} in PMS response"))),
        }
    };
    let report_raw = row
        .get("report")
        .ok_or_else(|| bad("missing import batch report in PMS response"))?;
    Ok(ImportBatch {
        id: imp_req_text(row, "id", "import batch")?,
        state: imp_req_text(row, "state", "import batch")?,
        version: imp_req_int(row, "version", "import batch")?,
        created_by: imp_req_text(row, "created_by", "import batch")?,
        approved_by: opt_text("approved_by")?,
        opening_journal_id: opt_text("opening_journal_id")?,
        created_at: imp_req_int(row, "created_at", "import batch")?,
        report: import_report_of(report_raw)?,
    })
}

fn import_batches_of(data: &Value) -> Result<Vec<ImportBatch>, PmsError> {
    let rows = data
        .as_array()
        .ok_or_else(|| bad("missing import batch list in PMS response"))?;
    rows.iter().map(import_batch_of).collect()
}

fn import_receipt_mismatch() -> PmsError {
    bad("import acknowledgement is incomplete in PMS response")
}

pub fn import_preview_receipt(data: &Value, definition: &Value) -> Result<ImportReport, PmsError> {
    let id = imp_req_text(data, "id", "import receipt")?;
    if id.trim().is_empty() || id.chars().count() > 200 {
        return Err(import_receipt_mismatch());
    }
    if data.get("version").and_then(Value::as_i64) != Some(1)
        || data.get("state").and_then(Value::as_str) != Some("preview")
    {
        return Err(import_receipt_mismatch());
    }
    let report_raw = data
        .get("report")
        .ok_or_else(import_receipt_mismatch)?;
    let report = import_report_of(report_raw).map_err(|_| import_receipt_mismatch())?;
    let (counts, totals) = import_definition_totals(definition).map_err(|_| import_receipt_mismatch())?;
    if report.counts != counts
        || report.totals != totals
        || report.can_approve != report.errors.is_empty()
    {
        return Err(import_receipt_mismatch());
    }
    Ok(report)
}

pub fn import_decision_receipt(
    data: &Value,
    id: &str,
    expected_version: i64,
    state: &str,
) -> Result<(), PmsError> {
    if data.get("id").and_then(Value::as_str) != Some(id)
        || data.get("version").and_then(Value::as_i64) != Some(expected_version + 1)
        || data.get("state").and_then(Value::as_str) != Some(state)
    {
        return Err(import_receipt_mismatch());
    }
    Ok(())
}

pub fn import_apply_receipt(
    data: &Value,
    id: &str,
    expected_version: i64,
    property_id: &str,
    property_version: i64,
) -> Result<(), PmsError> {
    import_decision_receipt(data, id, expected_version, "applied")?;
    if data.get("propertyId").and_then(Value::as_str) != Some(property_id)
        || data.get("propertyVersion").and_then(Value::as_i64) != Some(property_version + 1)
    {
        return Err(import_receipt_mismatch());
    }
    Ok(())
}

pub fn scoped_front_access(
    choices: &[crate::screens::FrontCompanyChoice],
    allowed_ids: &[String],
    remembered: Option<&str>,
    location_paths: &[&str],
    choose: bool,
) -> crate::screens::FrontAccess {
    let complete: Vec<crate::screens::FrontCompanyChoice> = choices
        .iter()
        .filter(|choice| {
            !choice.id.trim().is_empty()
                && !choice.label.trim().is_empty()
                && !choice.holding.trim().is_empty()
                && !choice.slug.trim().is_empty()
        })
        .cloned()
        .collect();
    let authorized = crate::screens::authorized_front_companies(&complete, allowed_ids);
    if authorized.is_empty()
        || !location_paths
            .iter()
            .any(|path| !path.trim().is_empty())
    {
        return crate::screens::FrontAccess::Denied;
    }
    if choose {
        return crate::screens::FrontAccess::Picker(authorized);
    }
    if let Some(target) = remembered {
        if !crate::screens::front_remembered_allowed(target, &authorized, location_paths) {
            return crate::screens::FrontAccess::Picker(authorized);
        }
    }
    crate::screens::front_access_decision(
        authorized,
        remembered.map(str::to_owned),
        location_paths,
        choose,
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionFrontChoice {
    pub choice: crate::screens::FrontCompanyChoice,
    pub location: String,
}

pub fn session_front_choice(
    work: Option<&WorkContext>,
    holding: &str,
) -> Option<SessionFrontChoice> {
    let work = work?;
    if !work.valid() || !slug(holding) {
        return None;
    }
    if work.lease_expired(erpx_client::now_ms()) {
        return None;
    }
    let id = work.company_id()?.trim();
    if id.is_empty() || id.chars().count() > 256 || id.chars().any(char::is_control) {
        return None;
    }
    let company_slug = work.company_slug()?;
    if !slug(company_slug) {
        return None;
    }
    let branch = work.branch_slug()?;
    if !slug(branch) {
        return None;
    }
    let location = match work.department_slug() {
        None => format!("branches/{branch}"),
        Some(department) if slug(department) => {
            format!("branches/{branch}/departments/{department}")
        }
        Some(_) => return None,
    };
    let label = work
        .company_name()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| company_slug.to_owned());
    Some(SessionFrontChoice {
        choice: crate::screens::FrontCompanyChoice {
            id: id.to_owned(),
            label,
            holding: holding.to_owned(),
            slug: company_slug.to_owned(),
        },
        location,
    })
}

pub trait PmsPort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }

    fn list_rooms<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, RoomPage>;
    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>>;
    fn list_stays<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, StayPage>;
    fn get_stay<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Stay>>;
    fn get_folio<'a>(&'a self, stay_id: &'a str) -> Fut<'a, Option<Folio>> {
        Box::pin(async move {
            let _ = stay_id;
            Err(PmsError::Invalid(
                "folio is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_guests<'a>(&'a self, stay_id: &'a str) -> Fut<'a, Vec<GuestOption>> {
        Box::pin(async move {
            let _ = stay_id;
            Err(PmsError::Invalid(
                "guest choices are not supported by this port".to_owned(),
            ))
        })
    }
    fn stay_action<'a>(&'a self, intent: &'a StayIntent) -> Fut<'a, Value> {
        Box::pin(async move {
            let _ = intent;
            Err(PmsError::Invalid(
                "stay actions are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_stays_in<'a>(
        &'a self,
        filter: &'a StayFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, StayPage> {
        Box::pin(async move {
            if filter.is_default() {
                self.list_stays(cursor).await
            } else {
                Err(PmsError::Invalid(
                    "stay filters are not supported by this port".to_owned(),
                ))
            }
        })
    }
    fn list_rooms_in<'a>(
        &'a self,
        filter: &'a RoomFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            if filter.is_default() {
                self.list_rooms(cursor).await
            } else {
                Err(PmsError::Invalid(
                    "room filters are not supported by this port".to_owned(),
                ))
            }
        })
    }
    fn list_tasks_in<'a>(
        &'a self,
        _filter: &'a RoomFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, HousekeepingPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "housekeeping is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_task<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Task>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "housekeeping is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_night_audits<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, NightAuditPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "night audit is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_night<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Night>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "night audit is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_cashier<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CashierPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "cashier shifts are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_credits<'a>(&'a self) -> Fut<'a, CreditPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "company credit is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_shift<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Shift>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "cashier shifts are not supported by this port".to_owned(),
            ))
        })
    }
    fn today<'a>(&'a self) -> Fut<'a, TodayView> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "today view is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_reservations_in<'a>(
        &'a self,
        _filter: &'a ReservationFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, ReservationPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "reservations are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_reservation<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<ReservationDetail>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "reservations are not supported by this port".to_owned(),
            ))
        })
    }
    fn reservation_change<'a>(
        &'a self,
        _command: &'a crate::booking::ChangeCommand,
        _key: &'a str,
    ) -> Fut<'a, crate::booking::ChangeReceipt> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "reservation changes are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_guest_accounts_in<'a>(
        &'a self,
        _filter: &'a AccountFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, GuestAccountPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "guest accounts are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_guest_account<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<GuestAccountDetail>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "guest accounts are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_entry<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Entry>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "guest account entries are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_hotel_sources<'a>(
        &'a self,
        _id: &'a str,
        _metric: &'a str,
        _business_date: &'a str,
        _page: i64,
    ) -> Fut<'a, HotelSourcesPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "hotel sources are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_hotel_record<'a>(
        &'a self,
        _id: &'a str,
        _property: &'a str,
    ) -> Fut<'a, Option<HotelSourceRow>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "hotel record is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_cashier_record<'a>(
        &'a self,
        _app: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
        _property: &'a str,
        _metric: &'a str,
        _business_date: &'a str,
        _page: i64,
    ) -> Fut<'a, Option<CashierRecord>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "cashier record is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_rooms_record<'a>(
        &'a self,
        _app: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
        _property: &'a str,
        _metric: &'a str,
        _business_date: &'a str,
        _page: i64,
    ) -> Fut<'a, Option<RoomsRecord>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "rooms record is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_push_settings<'a>(&'a self) -> Fut<'a, PushSettings> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "notification settings are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_front_desk_record<'a>(
        &'a self,
        _app: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
        _property: &'a str,
        _metric: &'a str,
        _business_date: &'a str,
        _page: i64,
    ) -> Fut<'a, Option<FrontDeskRecord>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "front desk record is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_housekeeping_record<'a>(
        &'a self,
        _app: &'a str,
        _kind: &'a str,
        _section: &'a str,
        _id: &'a str,
        _property: &'a str,
        _metric: &'a str,
        _business_date: &'a str,
        _page: i64,
    ) -> Fut<'a, Option<HousekeepingRecord>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "housekeeping record is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_charge_corrections<'a>(&'a self) -> Fut<'a, ChargeCorrectionPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "charge corrections are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_refunds<'a>(&'a self) -> Fut<'a, Vec<Refund>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "refunds are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_counter_refund<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<CounterRefund>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "counter refunds are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_transfers<'a>(&'a self) -> Fut<'a, TransferPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "bank transfers are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_guests_in<'a>(
        &'a self,
        _filter: &'a GuestFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, GuestPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "guests are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_guest<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Guest>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "guests are not supported by this port".to_owned(),
            ))
        })
    }
    fn section_action<'a>(&'a self, _intent: &'a SectionIntent) -> Fut<'a, Value> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "section actions are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_inventory_in<'a>(
        &'a self,
        _filter: &'a InventoryFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, InventoryPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "inventory is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_item<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Item>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "inventory is not supported by this port".to_owned(),
            ))
        })
    }
    fn report_range_in<'a>(&'a self, _filter: &'a ReportFilter) -> Fut<'a, RangeReport> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "reports are not supported by this port".to_owned(),
            ))
        })
    }
    fn report_entries_in<'a>(
        &'a self,
        _filter: &'a ReportEntriesFilter,
    ) -> Fut<'a, ReportEntries> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "reports are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_document<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Document>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "documents are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_documents<'a>(&'a self, _property_id: &'a str) -> Fut<'a, Vec<DocumentSummary>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "documents are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_document_postings<'a>(
        &'a self,
        _property_id: &'a str,
        _document_id: &'a str,
    ) -> Fut<'a, Option<Vec<String>>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "documents are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_settings<'a>(&'a self, _property_id: Option<&'a str>) -> Fut<'a, SettingsPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "settings are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_booking_settings<'a>(
        &'a self,
        _property_id: Option<&'a str>,
    ) -> Fut<'a, BookingSettingsPage> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "booking settings are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_booking_emails<'a>(
        &'a self,
        _property_id: Option<&'a str>,
    ) -> Fut<'a, Vec<BookingEmail>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "booking emails are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_import_batches<'a>(&'a self, _property_id: &'a str) -> Fut<'a, Vec<ImportBatch>> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "imports are not supported by this port".to_owned(),
            ))
        })
    }
    fn import_action<'a>(&'a self, _intent: &'a ImportIntent) -> Fut<'a, Value> {
        Box::pin(async move {
            Err(PmsError::Invalid(
                "imports are not supported by this port".to_owned(),
            ))
        })
    }
    fn front_access<'a>(
        &'a self,
        remembered: Option<&'a str>,
        choose: bool,
    ) -> Fut<'a, crate::screens::FrontAccess> {
        Box::pin(async move {
            let _ = (remembered, choose);
            Ok(crate::screens::FrontAccess::Denied)
        })
    }
}

const STALE_IDENTITY_HEADERS: [&str; 6] = [
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-requested-company",
];

#[derive(Clone, PartialEq)]
enum PendingIntent {
    Stay(StayIntent),
    Section(SectionIntent),
    Import(ImportIntent),
    Reservation(crate::booking::ChangeCommand),
}

#[derive(Clone, PartialEq)]
struct PendingPin {
    intent: PendingIntent,
    body: String,
    facts: Option<(String, i64, Option<i64>)>,
    acked: bool,
}

use crate::booking::{ChangeCommand, ChangeReceipt, ReservationChangePort, change_body, receipt_of};

pub(crate) const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-revision",
    "x-erpx-context-assignment",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpReservationChangePort<T: Transport> {
    base: String,
    slug: String,
    origin: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpReservationChangePort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        origin: impl Into<String>,
        headers: Vec<(String, String)>,
        context: Option<Context>,
        transport: T,
    ) -> Result<Self, PmsError> {
        let base = base_url.into().trim_end_matches('/').to_owned();
        let slug = holding_slug.into();
        let origin = origin.into();
        if base.is_empty() || slug.is_empty() || !origin.starts_with("https://") {
            return Err(PmsError::Invalid(
                "reservation change destination is incomplete".to_owned(),
            ));
        }
        Ok(Self {
            base,
            slug,
            origin,
            headers,
            context,
            transport,
        })
    }

    fn url(&self) -> String {
        let mut query = String::new();
        if let Some(context) = &self.context {
            let mut parts: Vec<String> = Vec::new();
            if let Some(branch) = context.branch() {
                parts.push(format!("branch={}", escape(branch)));
            }
            if let Some(department) = context.department() {
                parts.push(format!("department={}", escape(department)));
            }
            if !parts.is_empty() {
                query = format!("?{}", parts.join("&"));
            }
        }
        format!(
            "{}/api/v1/holdings/{}/pms/reservation{query}",
            self.base,
            escape(&self.slug)
        )
    }

    fn send_headers(&self, key: &str) -> Vec<(String, String)> {
        let blocked = ["cookie", "authorization", "origin", "content-type", "idempotency-key"];
        let mut out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                let lower = name.to_ascii_lowercase();
                if blocked.contains(&lower.as_str()) {
                    return false;
                }
                !CTX_HEADERS.contains(&lower.as_str())
            })
            .cloned()
            .collect();
        if let Some(context) = &self.context {
            out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
            out.push((CTX_HEADERS[1].to_owned(), context.revision().to_string()));
            out.push((CTX_HEADERS[2].to_owned(), context.assignment().to_owned()));
            out.push((
                CTX_HEADERS[3].to_owned(),
                context.assignment_version().to_string(),
            ));
        }
        if !out.iter().any(|(name, _)| name.eq_ignore_ascii_case("accept")) {
            out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        out.push(("content-type".to_owned(), "application/json".to_owned()));
        out.push(("origin".to_owned(), self.origin.clone()));
        out.push(("idempotency-key".to_owned(), key.to_owned()));
        out
    }

    fn post(&self, body: &str, key: &str) -> Result<TransportResponse, PmsError> {
        if !valid_command_key(key) {
            return Err(PmsError::Invalid(
                "this change cannot start safely on this device".to_owned(),
            ));
        }
        let reply = self
            .transport
            .post(&self.url(), &self.send_headers(key), body)
            .map_err(PmsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let message =
            error_message(&reply.body).unwrap_or_else(|| format!("http {}", reply.status));
        Err(match reply.status {
            401 => PmsError::Unauthorized,
            403 => PmsError::Forbidden,
            404 => PmsError::NotFound,
            409 => PmsError::Conflict(match error_code(&reply.body) {
                Some(code) if !code.is_empty() && code != message => {
                    format!("{code}: {message}")
                }
                _ => message,
            }),
            400 | 422 => PmsError::Invalid(message),
            _ => PmsError::Unavailable(message),
        })
    }
}

impl<T: Transport + Send + Sync> ReservationChangePort for HttpReservationChangePort<T> {
    fn reservation_change<'a>(
        &'a self,
        command: &'a ChangeCommand,
        key: &'a str,
    ) -> Fut<'a, ChangeReceipt> {
        Box::pin(async move {
            let reply = self.post(&change_body(command).to_string(), key)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| PmsError::Unavailable(error.to_string()))?;
            let data = root
                .get("data")
                .cloned()
                .ok_or_else(|| PmsError::Unavailable("missing data envelope".to_owned()))?;
            receipt_of(
                &data,
                &command.request.reservation_id,
                &command.property_id,
                command.expected_version,
            )
        })
    }
}

pub struct HttpPmsPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    work: Option<WorkContext>,
    transport: T,
    pins: Mutex<HashMap<String, PendingPin>>,
}

impl<T: Transport> HttpPmsPort<T> {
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
            work: None,
            transport,
            pins: Mutex::new(HashMap::new()),
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        self.context_user =
            (!user_id.is_empty()
                && user_id.len() <= 256
                && user_id.chars().all(|ch| (' '..='~').contains(&ch)))
            .then_some(user_id);
        self
    }

    pub fn with_work_context(mut self, work: WorkContext) -> Self {
        self.work = Some(work);
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let base = public_headers(&self.headers, &STALE_IDENTITY_HEADERS);
        scoped_headers(&base, self.context.as_ref(), self.context_user.as_deref())
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/pms{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn push_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/push",
            self.base,
            escape(&self.slug)
        )
    }

    fn get_push_reply(&self) -> Result<TransportResponse, PmsError> {
        if self.slug.is_empty() {
            return Err(PmsError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.push_url(), &self.send_headers())
            .map_err(PmsError::Unavailable)?;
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, PmsError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, PmsError> {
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

    fn detail_body(&self, id: &str) -> Result<Value, PmsError> {
        let suffix = format!("?view=detail&id={}", escape(id));
        let reply = self.get(&suffix)?;
        data_of(&reply.body)
    }

    fn detail_opt(&self, id: &str) -> Result<Option<Value>, PmsError> {
        let suffix = format!("?view=detail&id={}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["PMS_RECORD_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        match snapshot_of(&data)? {
            Some(_) => Ok(Some(data)),
            None => Ok(None),
        }
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, PmsError> {
        if self.slug.is_empty() {
            return Err(PmsError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(PmsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let message =
            error_message(&reply.body).unwrap_or_else(|| format!("http {}", reply.status));
        Err(match reply.status {
            401 => PmsError::Unauthorized,
            403 => PmsError::Forbidden,
            404 => PmsError::NotFound,
            409 => {
                PmsError::Conflict(conflict_text(error_code(&reply.body), message))
            }
            400 | 422 => PmsError::Invalid(message),
            _ => PmsError::Unavailable(message),
        })
    }

    fn stay_facts(&self, id: &str) -> Result<(String, i64, i64), PmsError> {
        let (property_id, property_version, record_version) =
            self.record_facts(id, "stay")?;
        let Some(stay_version) = record_version else {
            return Err(bad("missing stay version in PMS response"));
        };
        Ok((property_id, property_version, stay_version))
    }

    fn record_facts(
        &self,
        id: &str,
        kind: &str,
    ) -> Result<(String, i64, Option<i64>), PmsError> {
        let data = self.detail_body(id)?;
        let Some(snapshot) = snapshot_of(&data)? else {
            return Err(bad("missing snapshot in PMS response"));
        };
        let (property_id, property_version) = property_id_version(snapshot)?;
        let row = records_of(snapshot)?
            .iter()
            .find(|row| {
                row.get("kind").and_then(Value::as_str) == Some(kind)
                    && row.get("id").and_then(Value::as_str) == Some(id)
            })
            .ok_or_else(|| bad("selected record missing from PMS response"))?;
        let record_version = row
            .get("version")
            .and_then(Value::as_i64)
            .filter(|version| *version >= 1)
            .ok_or_else(|| bad("missing record version in PMS response"))?;
        Ok((property_id, property_version, Some(record_version)))
    }

    fn property_facts(&self, suffix: &str) -> Result<(String, i64), PmsError> {
        let reply = self.get(suffix)?;
        let data = data_of(&reply.body)?;
        let Some(snapshot) = snapshot_of(&data)? else {
            return Err(bad("missing snapshot in PMS response"));
        };
        property_id_version(snapshot)
    }

    fn pending_pin(
        &self,
        key: &str,
        intent: &PendingIntent,
    ) -> Result<Option<PendingPin>, PmsError> {
        let pins = self.pins.lock().expect("pending command pins lock");
        match pins.get(key) {
            None => Ok(None),
            Some(pin) if pin.intent == *intent && pin.acked => Err(acked_receipt_error()),
            Some(pin) if pin.intent == *intent => Ok(Some(pin.clone())),
            Some(_) => Err(PmsError::Conflict(
                "this key already belongs to the original action; nothing was sent. Reload the page, then try again."
                    .to_owned(),
            )),
        }
    }

    fn store_pending(
        &self,
        key: &str,
        intent: PendingIntent,
        body: String,
        facts: Option<(String, i64, Option<i64>)>,
    ) {
        self.pins
            .lock()
            .expect("pending command pins lock")
            .insert(
                key.to_owned(),
                PendingPin {
                    intent,
                    body,
                    facts,
                    acked: false,
                },
            );
    }

    fn mark_acked(&self, key: &str) {
        if let Ok(mut pins) = self.pins.lock() {
            if let Some(pin) = pins.get_mut(key) {
                pin.acked = true;
            }
        }
    }

    fn acked_error(&self, key: &str, error: PmsError) -> PmsError {
        let acked = self
            .pins
            .lock()
            .map(|pins| pins.get(key).is_some_and(|pin| pin.acked))
            .unwrap_or(false);
        if acked {
            acked_receipt_error()
        } else {
            error
        }
    }

    fn drop_pin(&self, key: &str) {
        if let Ok(mut pins) = self.pins.lock() {
            pins.remove(key);
        }
    }

    fn post_settled(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, PmsError> {
        match self.post(suffix, body, key) {
            Ok(reply) => Ok(reply),
            Err(err) => {
                if !matches!(err, PmsError::Unavailable(_)) {
                    self.drop_pin(key);
                }
                Err(err)
            }
        }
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
    fn into_error(self) -> PmsError {
        match self {
            FetchError::Transport(message) => PmsError::Unavailable(message),
            FetchError::Invalid(message) => PmsError::Invalid(message),
            FetchError::Http {
                status,
                code,
                message,
            } => match status {
                401 => PmsError::Unauthorized,
                403 => PmsError::Forbidden,
                404 => PmsError::NotFound,
                409 => PmsError::Conflict(conflict_text(code, message)),
                400 | 422 => PmsError::Invalid(message),
                _ => PmsError::Unavailable(message),
            },
        }
    }
}

fn bad(message: &str) -> PmsError {
    PmsError::Unavailable(message.to_owned())
}

fn acked_receipt_error() -> PmsError {
    PmsError::Conflict(
        "the server accepted this change but the receipt could not be verified; nothing was resent. Reload the record to check whether it landed before trying again."
            .to_owned(),
    )
}

fn conflict_text(code: Option<String>, message: String) -> String {
    match code {
        Some(code) if !code.is_empty() && code != message => format!("{code}: {message}"),
        _ => message,
    }
}

fn data_of(body: &str) -> Result<Value, PmsError> {
    data_envelope(body).map_err(PmsError::Unavailable)
}

struct Meta {
    ids: Vec<String>,
    page: u32,
    has_next: bool,
}

fn snapshot_of(data: &Value) -> Result<Option<&Value>, PmsError> {
    let snapshot = data
        .get("snapshot")
        .ok_or_else(|| bad("missing snapshot in PMS response"))?;
    if snapshot.is_null() {
        return Ok(None);
    }
    if !snapshot.is_object() {
        return Err(bad("malformed snapshot in PMS response"));
    }
    Ok(Some(snapshot))
}

fn push_bad() -> PmsError {
    bad("invalid notification settings")
}

fn session_text(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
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

fn push_settings_of(body: &str) -> Result<PushSettings, PmsError> {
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

fn meta_of(snapshot: &Value) -> Result<Meta, PmsError> {
    let meta = snapshot
        .get("listMeta")
        .filter(|value| !value.is_null())
        .ok_or_else(|| bad("missing listMeta in PMS response"))?;
    if !meta.is_object() {
        return Err(bad("malformed listMeta in PMS response"));
    }
    let ids = meta
        .get("ids")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing ids in PMS response"))?
        .iter()
        .map(|value| {
            value
                .as_str()
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| bad("malformed id in PMS response"))
        })
        .collect::<Result<Vec<String>, PmsError>>()?;
    let page = meta
        .get("page")
        .and_then(Value::as_u64)
        .and_then(|page| u32::try_from(page).ok())
        .ok_or_else(|| bad("missing page in PMS response"))?;
    let has_next = meta
        .get("hasNext")
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing hasNext in PMS response"))?;
    Ok(Meta {
        ids,
        page,
        has_next,
    })
}

fn next_cursor_of(meta: &Meta) -> Result<Option<String>, PmsError> {
    if !meta.has_next {
        return Ok(None);
    }
    meta.page
        .checked_add(1)
        .map(|page| Some(page.to_string()))
        .ok_or_else(|| bad("malformed page in PMS response"))
}

fn records_of(snapshot: &Value) -> Result<&Vec<Value>, PmsError> {
    snapshot
        .get("records")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing records in PMS response"))
}

fn row_by_id<'a>(snapshot: &'a Value, id: &str) -> Result<Option<&'a Value>, PmsError> {
    Ok(records_of(snapshot)?
        .iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(id)))
}

fn row_kind(row: &Value) -> Result<&str, PmsError> {
    if !row.is_object() {
        return Err(bad("malformed record in PMS response"));
    }
    row.get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing kind in PMS response"))
}

fn req_id(row: &Value) -> Result<String, PmsError> {
    row.get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| bad("missing id in PMS response"))
}

fn req_data(row: &Value) -> Result<&Value, PmsError> {
    let data = row
        .get("data")
        .ok_or_else(|| bad("missing data in PMS record"))?;
    if !data.is_object() {
        return Err(bad("malformed data in PMS record"));
    }
    Ok(data)
}

fn req_text<'a>(
    data: &'a Value,
    keys: &[&str],
    non_empty: bool,
    what: &str,
) -> Result<&'a str, PmsError> {
    for key in keys {
        if let Some(value) = data.get(*key) {
            let text = value
                .as_str()
                .ok_or_else(|| bad(&format!("malformed {what} in PMS response")))?;
            if non_empty && text.trim().is_empty() {
                return Err(bad(&format!("missing {what} in PMS response")));
            }
            return Ok(text);
        }
    }
    Err(bad(&format!("missing {what} in PMS response")))
}

fn page_of<T: Clone>(
    items: Vec<T>,
    meta: &Meta,
    key: impl Fn(&T) -> &str,
) -> Result<Vec<T>, PmsError> {
    let mut out = Vec::with_capacity(meta.ids.len());
    for id in &meta.ids {
        match items.iter().find(|item| key(item) == id.as_str()) {
            Some(item) => out.push(item.clone()),
            None => return Err(bad("list id missing from PMS records")),
        }
    }
    Ok(out)
}

fn room_of(row: &Value) -> Result<Room, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    let active = data
        .get("active")
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing active in PMS room response"))?;
    let dnd = match data.get("dnd") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err(bad("malformed dnd in PMS room response")),
    };
    Ok(Room {
        id,
        number: req_text(data, &["number"], true, "room number")?.to_owned(),
        type_id: req_text(data, &["typeId"], true, "room type")?.to_owned(),
        building: req_text(data, &["building"], false, "building")?.to_owned(),
        floor: req_text(data, &["floor"], false, "floor")?.to_owned(),
        cleanliness: req_text(data, &["cleanliness", "state"], true, "cleanliness")?.to_owned(),
        active,
        dnd,
    })
}

fn rooms_of(snapshot: &Value) -> Result<Vec<Room>, PmsError> {
    let mut rooms = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "room" {
            rooms.push(room_of(row)?);
        }
    }
    Ok(rooms)
}

fn stay_total(data: &Value) -> Result<i64, PmsError> {
    let nights = data
        .get("prices")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing prices in PMS stay response"))?;
    let mut total: i64 = 0;
    for night in nights {
        if !night.is_object() {
            return Err(bad("malformed price night in PMS stay response"));
        }
        let amount = match night.get("total") {
            Some(value) => value
                .as_i64()
                .ok_or_else(|| bad("malformed total in PMS stay response"))?,
            None => {
                let part = |key: &str| {
                    night
                        .get(key)
                        .and_then(Value::as_i64)
                        .ok_or_else(|| bad("missing price part in PMS stay response"))
                };
                let parts = part("net")?
                    .checked_add(part("service")?)
                    .ok_or_else(|| bad("malformed total in PMS stay response"))?;
                parts
                    .checked_add(part("tax")?)
                    .ok_or_else(|| bad("malformed total in PMS stay response"))?
            }
        };
        total = total
            .checked_add(amount)
            .ok_or_else(|| bad("malformed total in PMS stay response"))?;
    }
    Ok(total)
}

fn permissions_of(data: &Value) -> Result<Vec<String>, PmsError> {
    match data.get("permissions") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            let mut out = Vec::with_capacity(list.len());
            for permission in list {
                out.push(
                    permission
                        .as_str()
                        .ok_or_else(|| bad("malformed permissions in PMS response"))?
                        .to_owned(),
                );
            }
            Ok(out)
        }
        Some(_) => Err(bad("malformed permissions in PMS response")),
    }
}

fn stay_of(row: &Value, currency: &str, permissions: &[String]) -> Result<Stay, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    let adults = data
        .get("adults")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("missing adults in PMS stay response"))?;
    Ok(Stay {
        id,
        state: req_text(data, &["state", "status"], true, "stay state")?.to_owned(),
        guest_id: req_text(data, &["guestId"], true, "guest")?.to_owned(),
        reservation_id: opt_text_of(data, "reservationId", "stay reservation")?,
        room_id: req_text(data, &["roomId"], false, "room")?.to_owned(),
        arrival: req_text(data, &["arrival"], true, "arrival")?.to_owned(),
        departure: req_text(data, &["departure"], true, "departure")?.to_owned(),
        adults,
        total_minor: stay_total(data)?,
        currency: currency.to_owned(),
        permissions: permissions.to_vec(),
    })
}

fn currency_of(snapshot: &Value) -> Option<String> {
    snapshot
        .get("property")?
        .get("config")?
        .get("currency")?
        .as_str()
        .filter(|currency| !currency.trim().is_empty())
        .map(str::to_owned)
}

fn stays_of(snapshot: &Value, permissions: &[String]) -> Result<Vec<Stay>, PmsError> {
    let mut stays = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "stay" {
            let currency =
                currency_of(snapshot).ok_or_else(|| bad("missing currency in PMS response"))?;
            stays.push(stay_of(row, &currency, permissions)?);
        }
    }
    Ok(stays)
}

fn folio_amount(data: &Value, key: &str) -> Result<i64, PmsError> {
    data.get(key)
        .and_then(Value::as_i64)
        .filter(|amount| (0..=MAX_LATE_FEE_MINOR).contains(amount))
        .ok_or_else(|| bad("missing folio amount in PMS response"))
}

fn folio_of(snapshot: &Value, data: &Value, stay_id: &str) -> Result<Option<Folio>, PmsError> {
    let mut account_id: Option<String> = None;
    for row in records_of(snapshot)? {
        if row_kind(row)? == "stay" && row.get("id").and_then(Value::as_str) == Some(stay_id) {
            account_id = Some(
                row.get("data")
                    .and_then(|record| record.get("guestAccountId"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_default(),
            );
            break;
        }
    }
    let Some(account_id) = account_id.filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    let mut found: Option<&Value> = None;
    for row in records_of(snapshot)? {
        if row_kind(row)? == "guest_account"
            && row.get("id").and_then(Value::as_str) == Some(account_id.as_str())
        {
            found = Some(row);
            break;
        }
    }
    let Some(row) = found else {
        return Ok(None);
    };
    let row_data = req_data(row)?;
    let state = req_text(row_data, &["state"], true, "folio state")?.to_owned();
    let permissions = permissions_of(data)?;
    let financial = permissions
        .iter()
        .any(|perm| matches!(perm.as_str(), "pms.cashier" | "pms.reports"));
    let (due_minor, advance_minor, deposit_minor) = if financial {
        (
            Some(folio_amount(row_data, "due")?),
            Some(folio_amount(row_data, "advance")?),
            Some(folio_amount(row_data, "deposit")?),
        )
    } else {
        (None, None, None)
    };
    Ok(Some(Folio {
        account_id,
        state,
        due_minor,
        advance_minor,
        deposit_minor,
        currency: currency_of(snapshot)
            .ok_or_else(|| bad("missing currency in PMS response"))?
            .to_owned(),
    }))
}

fn guests_of(snapshot: &Value) -> Result<Vec<GuestOption>, PmsError> {
    let mut guests: Vec<GuestOption> = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? != "guest" {
            continue;
        }
        let id = req_id(row)?;
        if guests.iter().any(|guest| guest.id == id) {
            continue;
        }
        let data = req_data(row)?;
        let name = match data.get("name") {
            Some(Value::String(name)) if !name.trim().is_empty() => name.trim().to_owned(),
            Some(Value::String(_)) | None => id.clone(),
            Some(_) => return Err(bad("malformed guest name in PMS response")),
        };
        guests.push(GuestOption { id, name });
    }
    guests.sort_by(|left, right| left.name.cmp(&right.name).then_with(|| left.id.cmp(&right.id)));
    Ok(guests)
}

fn page_suffix(path: &str, cursor: Option<&str>) -> Result<String, PmsError> {
    match cursor {
        Some(cursor) if !cursor.is_empty() => {
            let page: u32 = cursor
                .parse()
                .map_err(|_| PmsError::Invalid("invalid page cursor".into()))?;
            Ok(format!("{path}?page={page}"))
        }
        _ => Ok(path.to_owned()),
    }
}

fn page_param(cursor: Option<&str>) -> Result<Option<String>, PmsError> {
    match cursor {
        Some(cursor) if !cursor.is_empty() => {
            let page: u32 = cursor
                .parse()
                .map_err(|_| PmsError::Invalid("invalid page cursor".into()))?;
            if page > 10_000 {
                return Err(PmsError::Invalid("invalid page cursor".into()));
            }
            Ok(Some(page.to_string()))
        }
        _ => Ok(None),
    }
}

pub fn page_no(cursor: Option<&str>) -> u32 {
    match cursor {
        Some(cursor) => cursor
            .parse::<u32>()
            .ok()
            .map_or(1, |page| page.saturating_add(1)),
        None => 1,
    }
}

pub fn prev_cursor(cursor: Option<&str>) -> Option<String> {
    match cursor.and_then(|value| value.parse::<u32>().ok()) {
        Some(page) if page > 1 => Some((page - 1).to_string()),
        _ => None,
    }
}

fn suffix(path: &str, params: Vec<String>) -> String {
    if params.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", params.join("&"))
    }
}

fn stay_suffix(filter: &StayFilter, cursor: Option<&str>) -> Result<String, PmsError> {
    let mut params = Vec::new();
    if !filter.status.is_empty() {
        params.push(format!("status={}", escape(&filter.status)));
    }
    if !filter.q.is_empty() {
        params.push(format!("q={}", escape(&filter.q)));
    }
    if let Some(from) = &filter.from {
        params.push(format!("from={}", escape(from)));
    }
    if let Some(to) = &filter.to {
        params.push(format!("to={}", escape(to)));
    }
    if let Some(page) = page_param(cursor)? {
        params.push(format!("page={page}"));
    }
    Ok(suffix("/front-desk", params))
}

fn room_suffix(filter: &RoomFilter, cursor: Option<&str>) -> Result<String, PmsError> {
    let mut params = Vec::new();
    if !filter.status.is_empty() {
        params.push(format!("status={}", escape(&filter.status)));
    }
    if !filter.q.is_empty() {
        params.push(format!("q={}", escape(&filter.q)));
    }
    if !filter.building.is_empty() {
        params.push(format!("building={}", escape(&filter.building)));
    }
    if !filter.floor.is_empty() {
        params.push(format!("floor={}", escape(&filter.floor)));
    }
    if let Some(type_id) = &filter.type_id {
        params.push(format!("typeId={}", escape(type_id)));
    }
    if let Some(from) = &filter.from {
        params.push(format!("from={}", escape(from)));
    }
    if let Some(to) = &filter.to {
        params.push(format!("to={}", escape(to)));
    }
    if let Some(page) = page_param(cursor)? {
        params.push(format!("page={page}"));
    }
    Ok(suffix("/rooms", params))
}

fn property_id_version(snapshot: &Value) -> Result<(String, i64), PmsError> {
    let property = snapshot
        .get("property")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing property in PMS response"))?;
    let property_id = property
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("missing property id in PMS response"))?
        .to_owned();
    let property_version = property
        .get("version")
        .and_then(Value::as_i64)
        .filter(|version| *version >= 1)
        .ok_or_else(|| bad("missing property version in PMS response"))?;
    Ok((property_id, property_version))
}

fn property_view_of(snapshot: &Value) -> Result<(String, String), PmsError> {
    let property = snapshot
        .get("property")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing property in PMS response"))?;
    let business_date = req_text(property, &["businessDate"], true, "business date")?.to_owned();
    let state = req_text(property, &["state"], false, "property state")?.to_owned();
    Ok((business_date, state))
}

fn user_id_of(data: &Value) -> Result<String, PmsError> {
    let user = req_text(data, &["userId"], true, "user")?;
    Ok(user.to_owned())
}

fn opt_text_of(data: &Value, key: &str, what: &str) -> Result<String, PmsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(value) => value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| bad(&format!("malformed {what} in PMS response"))),
    }
}

fn str_list_of(data: &Value, key: &str, what: &str) -> Result<Vec<String>, PmsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            let mut out = Vec::with_capacity(list.len());
            for value in list {
                out.push(
                    value
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| bad(&format!("malformed {what} in PMS response")))?,
                );
            }
            Ok(out)
        }
        Some(_) => Err(bad(&format!("malformed {what} in PMS response"))),
    }
}

fn staff_of(data: &Value) -> Result<Vec<StaffOption>, PmsError> {
    match data.get("staff") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            let mut out = Vec::with_capacity(list.len());
            for row in list {
                if !row.is_object() {
                    return Err(bad("malformed staff in PMS response"));
                }
                let id = req_text(row, &["id"], true, "staff id")?.to_owned();
                let name = opt_text_of(row, "name", "staff name")?;
                out.push(StaffOption {
                    name: if name.trim().is_empty() { id.clone() } else { name },
                    id,
                });
            }
            Ok(out)
        }
        Some(_) => Err(bad("malformed staff in PMS response")),
    }
}

fn task_of(row: &Value) -> Result<Task, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    Ok(Task {
        id,
        room_id: req_text(data, &["roomId"], true, "task room")?.to_owned(),
        kind: req_text(data, &["type"], true, "task type")?.to_owned(),
        date: req_text(data, &["date"], true, "task date")?.to_owned(),
        state: req_text(data, &["state"], true, "task state")?.to_owned(),
        priority: opt_text_of(data, "priority", "task priority")?,
        assignee_id: opt_text_of(data, "assigneeId", "task assignee")?,
        checklist: str_list_of(data, "checklist", "task checklist")?,
        checked: str_list_of(data, "checked", "task checked")?,
        notes: opt_text_of(data, "notes", "task notes")?,
        completed_by: opt_text_of(data, "completedBy", "task completer")?,
    })
}

fn tasks_of(snapshot: &Value) -> Result<Vec<Task>, PmsError> {
    let mut tasks = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "task" {
            tasks.push(task_of(row)?);
        }
    }
    Ok(tasks)
}

fn block_of(row: &Value) -> Result<MaintenanceBlock, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    let quantity = req_int_of(data, "quantity", "block quantity")?;
    Ok(MaintenanceBlock {
        id,
        name: opt_text_of(data, "name", "block name")?,
        room_id: opt_text_of(data, "roomId", "block room")?,
        type_id: opt_text_of(data, "typeId", "block room type")?,
        from: opt_text_of(data, "from", "block start")?,
        to: opt_text_of(data, "to", "block end")?,
        release_date: opt_text_of(data, "releaseDate", "block release date")?,
        quantity,
        kind: req_text(data, &["kind"], true, "block kind")?.to_owned(),
        state: req_text(data, &["state"], true, "block state")?.to_owned(),
    })
}

fn blocks_of(snapshot: &Value) -> Result<Vec<MaintenanceBlock>, PmsError> {
    let mut blocks = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "block" {
            blocks.push(block_of(row)?);
        }
    }
    Ok(blocks)
}

fn night_of(row: &Value) -> Result<Night, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    Ok(Night {
        id,
        date: req_text(data, &["date"], true, "night date")?.to_owned(),
        state: req_text(data, &["state"], true, "night state")?.to_owned(),
        message: opt_text_of(data, "message", "night message")?,
    })
}

fn nights_of(snapshot: &Value) -> Result<Vec<Night>, PmsError> {
    let mut nights = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "night" {
            nights.push(night_of(row)?);
        }
    }
    Ok(nights)
}

fn shift_of(row: &Value) -> Result<Shift, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    Ok(Shift {
        id,
        name: req_text(data, &["name"], false, "shift name")?.to_owned(),
        user_id: req_text(data, &["userId"], true, "shift holder")?.to_owned(),
        date: req_text(data, &["date"], true, "shift date")?.to_owned(),
        state: req_text(data, &["state"], true, "shift state")?.to_owned(),
        opening_minor: req_int_of(data, "opening", "shift opening cash")?,
        cash_minor: req_int_of(data, "cash", "shift cash")?,
        counted_minor: req_int_of(data, "counted", "counted cash")?,
        variance_minor: req_int_of(data, "variance", "shift variance")?,
        handover: opt_text_of(data, "handover", "shift handover")?,
        reviewed_by: opt_text_of(data, "reviewedBy", "shift reviewer")?,
    })
}

fn shifts_of(snapshot: &Value) -> Result<Vec<Shift>, PmsError> {
    let mut shifts = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "shift" {
            shifts.push(shift_of(row)?);
        }
    }
    Ok(shifts)
}

fn credit_of(row: &Value) -> Result<Credit, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    Ok(Credit {
        id,
        party_id: req_text(data, &["partyId"], true, "credit customer")?.to_owned(),
        limit_minor: req_int_of(data, "limit", "credit limit")?,
        terms: req_int_of(data, "terms", "credit terms")?,
        state: req_text(data, &["state"], true, "credit state")?.to_owned(),
        requested_by: req_text(data, &["requestedBy"], true, "credit requester")?.to_owned(),
        approved_by: opt_text_of(data, "approvedBy", "credit approver")?,
    })
}

fn credits_of(snapshot: &Value) -> Result<Vec<Credit>, PmsError> {
    let mut credits = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "credit" {
            credits.push(credit_of(row)?);
        }
    }
    Ok(credits)
}

fn parties_of(data: &Value) -> Result<Vec<PartyOption>, PmsError> {
    match data.get("parties") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            let mut out = Vec::with_capacity(list.len());
            for row in list {
                if !row.is_object() {
                    return Err(bad("malformed parties in PMS response"));
                }
                let id = req_text(row, &["id"], true, "party id")?.to_owned();
                let name = opt_text_of(row, "name", "party name")?;
                out.push(PartyOption {
                    name: if name.trim().is_empty() { id.clone() } else { name },
                    id,
                });
            }
            Ok(out)
        }
        Some(_) => Err(bad("malformed parties in PMS response")),
    }
}

fn credit_page_of(body: &str) -> Result<CreditPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(CreditPage {
            items: Vec::new(),
            parties: Vec::new(),
            permissions: Vec::new(),
            user_id: String::new(),
            currency: String::new(),
        });
    };
    Ok(CreditPage {
        items: credits_of(snapshot)?,
        parties: parties_of(&data)?,
        permissions: permissions_of(&data)?,
        user_id: user_id_of(&data)?,
        currency: currency_of(snapshot).unwrap_or_default(),
    })
}

fn item_of(row: &Value) -> Result<Item, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    Ok(Item {
        id,
        name: req_text(data, &["name"], true, "item name")?.to_owned(),
        kind: req_text(data, &["kind"], true, "item type")?.to_owned(),
        product_id: req_text(data, &["productId"], true, "item product")?.to_owned(),
        warehouse_id: req_text(data, &["warehouseId"], true, "item warehouse")?.to_owned(),
        price_minor: req_int_of(data, "price", "item price")?,
        clean: req_int_of(data, "clean", "clean stock")?,
        issued: req_int_of(data, "issued", "issued stock")?,
        laundry: req_int_of(data, "laundry", "laundry stock")?,
        lost_count: req_int_of(data, "lost", "lost stock")?,
    })
}

fn items_of(snapshot: &Value) -> Result<Vec<Item>, PmsError> {
    let mut items = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "item" {
            items.push(item_of(row)?);
        }
    }
    Ok(items)
}

fn movement_of(row: &Value) -> Result<Movement, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    Ok(Movement {
        id,
        item_id: req_text(data, &["itemId"], true, "movement item")?.to_owned(),
        room_id: opt_text_of(data, "roomId", "movement room")?,
        kind: req_text(data, &["kind"], true, "movement type")?.to_owned(),
        quantity: req_int_of(data, "quantity", "movement quantity")?,
        reason: opt_text_of(data, "reason", "movement reason")?,
        date: opt_text_of(data, "date", "movement date")?,
    })
}

fn movements_of(snapshot: &Value) -> Result<Vec<Movement>, PmsError> {
    let mut movements = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "movement" {
            movements.push(movement_of(row)?);
        }
    }
    Ok(movements)
}

fn lost_of(row: &Value) -> Result<LostItem, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    Ok(LostItem {
        id,
        description: req_text(data, &["description"], true, "lost description")?.to_owned(),
        room_id: opt_text_of(data, "roomId", "lost room")?,
        guest_id: opt_text_of(data, "guestId", "lost guest")?,
        location: opt_text_of(data, "location", "lost location")?,
        notes: opt_text_of(data, "notes", "lost notes")?,
        found_date: opt_text_of(data, "foundDate", "lost found date")?,
        state: req_text(data, &["state"], true, "lost state")?.to_owned(),
    })
}

fn lost_items_of(snapshot: &Value) -> Result<Vec<LostItem>, PmsError> {
    let mut lost_items = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "lost" {
            lost_items.push(lost_of(row)?);
        }
    }
    Ok(lost_items)
}

fn req_int_of(data: &Value, key: &str, what: &str) -> Result<i64, PmsError> {
    data.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| bad(&format!("missing {what} in PMS response")))
}

fn day_controls_of(data: &Value) -> Result<Option<DayControls>, PmsError> {
    match data.get("dayControls") {
        None | Some(Value::Null) => Ok(None),
        Some(value) if !value.is_object() => {
            Err(bad("malformed day controls in PMS response"))
        }
        Some(value) => Ok(Some(DayControls {
            business_date: req_text(value, &["businessDate"], true, "day controls date")?
                .to_owned(),
            open_bills: req_int_of(value, "openBills", "open bills")?,
            pending_payments: req_int_of(value, "pendingPayments", "pending payments")?,
            open_shifts: req_int_of(value, "openShifts", "open shifts")?,
            direct_sales_minor: req_int_of(value, "directSalesMinor", "direct sales")?,
            room_charges_minor: req_int_of(value, "roomChargesMinor", "room charges")?,
            cash_received_minor: req_int_of(value, "cashReceivedMinor", "cash received")?,
            verified_transfer_minor: req_int_of(
                value,
                "verifiedTransferMinor",
                "verified transfers",
            )?,
            stock_value_minor: req_int_of(value, "stockValueMinor", "stock value")?,
            stock_ledger_minor: req_int_of(value, "stockLedgerMinor", "stock ledger")?,
            blockers: str_list_of(value, "blockers", "day controls blockers")?,
        })),
    }
}

fn account_of(
    row: &Value,
    currency: &str,
    financial: bool,
) -> Result<GuestAccount, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    let (due_minor, advance_minor, deposit_minor) = if financial {
        (
            Some(folio_amount(data, "due")?),
            Some(folio_amount(data, "advance")?),
            Some(folio_amount(data, "deposit")?),
        )
    } else {
        (None, None, None)
    };
    Ok(GuestAccount {
        id,
        name: req_text(data, &["name"], false, "guest account name")?.to_owned(),
        guest_id: req_text(data, &["guestId"], false, "guest account guest")?.to_owned(),
        reservation_id: opt_text_of(data, "reservationId", "guest account reservation")?,
        state: req_text(data, &["state"], true, "guest account state")?.to_owned(),
        due_minor,
        advance_minor,
        deposit_minor,
        currency: currency.to_owned(),
    })
}

fn accounts_of(
    snapshot: &Value,
    financial: bool,
) -> Result<Vec<GuestAccount>, PmsError> {
    let mut accounts = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "guest_account" {
            let currency = currency_of(snapshot)
                .ok_or_else(|| bad("missing currency in PMS response"))?;
            accounts.push(account_of(row, &currency, financial)?);
        }
    }
    Ok(accounts)
}

fn entry_of(row: &Value, currency: &str) -> Result<Entry, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    let net = req_int_of(data, "net", "entry net")?;
    let service = req_int_of(data, "service", "entry service")?;
    let tax = req_int_of(data, "tax", "entry tax")?;
    let total = req_int_of(data, "total", "entry total")?;
    if net
        .checked_add(service)
        .and_then(|sum| sum.checked_add(tax))
        != Some(total)
    {
        return Err(bad("malformed entry total in PMS response"));
    }
    Ok(Entry {
        id,
        account_id: req_text(data, &["guestAccountId"], true, "entry account")?.to_owned(),
        date: opt_text_of(data, "date", "entry date")?,
        description: opt_text_of(data, "description", "entry description")?,
        kind: req_text(data, &["kind"], true, "entry kind")?.to_owned(),
        reference: opt_text_of(data, "reference", "entry reference")?,
        total_minor: total,
        net_minor: net,
        service_minor: service,
        tax_minor: tax,
        method: opt_text_of(data, "method", "entry method")?,
        original_id: opt_text_of(data, "originalId", "entry original")?,
        source_key: opt_text_of(data, "sourceKey", "entry source")?,
        currency: currency.to_owned(),
    })
}

fn entries_of(snapshot: &Value) -> Result<Vec<Entry>, PmsError> {
    let mut entries = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "entry" {
            let currency = currency_of(snapshot)
                .ok_or_else(|| bad("missing currency in PMS response"))?;
            entries.push(entry_of(row, &currency)?);
        }
    }
    Ok(entries)
}

fn entry_detail_of(snapshot: &Value, id: &str) -> Result<Option<Entry>, PmsError> {
    let Some(row) = row_by_id(snapshot, id)? else {
        return Err(bad("selected entry missing from PMS response"));
    };
    if row_kind(row)? != "entry" {
        return Ok(None);
    }
    property_id_version(snapshot)?;
    let currency =
        currency_of(snapshot).ok_or_else(|| bad("missing currency in PMS response"))?;
    let entry = entry_of(row, &currency)?;
    if entry.id != id {
        return Err(bad("entry id mismatch in PMS response"));
    }
    Ok(Some(entry))
}

const HOTEL_SOURCE_DATA_KEYS: [&str; 18] = [
    "name",
    "number",
    "description",
    "kind",
    "state",
    "cleanliness",
    "active",
    "roomId",
    "guestAccountId",
    "arrival",
    "departure",
    "date",
    "reference",
    "quantity",
    "net",
    "service",
    "tax",
    "total",
];

fn opt_int_of(data: &Value, key: &str, what: &str) -> Result<Option<i64>, PmsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .map(Some)
            .ok_or_else(|| bad(&format!("malformed {what} in PMS response"))),
    }
}

fn opt_f64_of(data: &Value, key: &str, what: &str) -> Result<Option<f64>, PmsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| bad(&format!("malformed {what} in PMS response"))),
    }
}

fn hotel_overview_of(data: &Value) -> Result<HotelOverview, PmsError> {
    if !data.is_object() {
        return Err(bad("malformed hotel in PMS response"));
    }
    Ok(HotelOverview {
        id: req_text(data, &["id"], true, "hotel id")?.to_owned(),
        name: req_text(data, &["name"], false, "hotel name")?.to_owned(),
        branch_id: opt_text_of(data, "branchId", "hotel branch")?,
        business_date: req_text(data, &["businessDate"], true, "hotel business date")?.to_owned(),
        state: req_text(data, &["state"], true, "hotel state")?.to_owned(),
        capacity: req_int_of(data, "capacity", "hotel capacity")?,
        sold: req_int_of(data, "sold", "hotel sold")?,
        inspected: req_int_of(data, "inspected", "hotel inspected")?,
        room_count: req_int_of(data, "roomCount", "hotel room count")?,
        arrivals: req_int_of(data, "arrivals", "hotel arrivals")?,
        departures: req_int_of(data, "departures", "hotel departures")?,
        currency: req_text(data, &["currency"], false, "hotel currency")?.to_owned(),
        occupancy: opt_f64_of(data, "occupancy", "hotel occupancy")?,
        room_revenue: opt_int_of(data, "roomRevenue", "hotel room revenue")?,
        adr: opt_f64_of(data, "adr", "hotel ADR")?,
        revpar: opt_f64_of(data, "revpar", "hotel RevPAR")?,
        receivable: opt_int_of(data, "receivable", "hotel receivable")?,
        advance: opt_int_of(data, "advance", "hotel advance")?,
        deposit: opt_int_of(data, "deposit", "hotel deposit")?,
    })
}

fn hotel_source_row_of(row: &Value, projected: bool) -> Result<HotelSourceRow, PmsError> {
    let data = row
        .get("data")
        .ok_or_else(|| bad("missing hotel source data in PMS response"))?;
    let Some(map) = data.as_object() else {
        return Err(bad("malformed hotel source data in PMS response"));
    };
    if projected
        && map
            .keys()
            .any(|key| !HOTEL_SOURCE_DATA_KEYS.contains(&key.as_str()))
    {
        return Err(bad("malformed hotel source data in PMS response"));
    }
    Ok(HotelSourceRow {
        id: req_id(row)?,
        kind: req_text(row, &["kind"], true, "hotel source kind")?.to_owned(),
        version: req_int_of(row, "version", "hotel source version")?,
        data: data.clone(),
    })
}

fn hotel_sources_of(
    body: &str,
    id: &str,
    metric: &str,
    business_date: &str,
    page: i64,
) -> Result<HotelSourcesPage, PmsError> {
    let data = data_of(body)?;
    let hotel = hotel_overview_of(
        data.get("hotel")
            .ok_or_else(|| bad("missing hotel in PMS response"))?,
    )?;
    if hotel.id != id {
        return Err(bad("mismatched hotel id in PMS response"));
    }
    if hotel.business_date != business_date {
        return Err(bad("mismatched hotel business date in PMS response"));
    }
    if req_text(&data, &["metric"], true, "hotel source metric")? != metric {
        return Err(bad("mismatched hotel source metric in PMS response"));
    }
    if req_int_of(&data, "page", "hotel source page")? != page {
        return Err(bad("mismatched hotel source page in PMS response"));
    }
    let has_next = data
        .get("hasNext")
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing hotel source hasNext in PMS response"))?;
    let rows = data
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing hotel source rows in PMS response"))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(hotel_source_row_of(row, true)?);
    }
    Ok(HotelSourcesPage {
        hotel,
        metric: metric.to_owned(),
        rows: out,
        page,
        has_next,
    })
}

fn hotel_record_of(
    body: &str,
    id: &str,
    property: &str,
) -> Result<Option<HotelSourceRow>, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(None);
    };
    let (property_id, _) = property_id_version(snapshot)?;
    if property_id != property {
        return Err(bad("mismatched hotel id in PMS response"));
    }
    let Some(row) = row_by_id(snapshot, id)? else {
        return Ok(None);
    };
    let record = hotel_source_row_of(row, false)?;
    if record.id != id || record.version < 1 {
        return Err(bad("mismatched hotel record in PMS response"));
    }
    Ok(Some(record))
}

fn refund_of(row: &Value) -> Result<Refund, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    Ok(Refund {
        id,
        guest_account_id: req_text(data, &["guestAccountId"], true, "refund guest account")?
            .to_owned(),
        amount_minor: req_int_of(data, "amount", "refund amount")?,
        pocket: req_text(data, &["pocket"], true, "refund pocket")?.to_owned(),
        reason: opt_text_of(data, "reason", "refund reason")?,
        state: req_text(data, &["state"], true, "refund state")?.to_owned(),
        requested_by: req_text(data, &["requestedBy"], true, "refund requester")?.to_owned(),
        approved_by: opt_text_of(data, "approvedBy", "refund approver")?,
    })
}

fn refunds_of(snapshot: &Value) -> Result<Vec<Refund>, PmsError> {
    let mut refunds = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "refund" {
            refunds.push(refund_of(row)?);
        }
    }
    Ok(refunds)
}

fn counter_refund_of(data: &Value, id: &str) -> Result<CounterRefund, PmsError> {
    if data.get("kind").and_then(Value::as_str) == Some("pms_booking_refund")
        || data.get("refundKind").and_then(Value::as_str) == Some("booking")
    {
        return Err(bad("booking refund is not a counter refund"));
    }
    if data.get("kind").and_then(Value::as_str) != Some("pms_counter_refund") {
        return Err(bad("malformed counter refund in PMS response"));
    }
    if data.get("refundKind").and_then(Value::as_str) != Some("counter") {
        return Err(bad("booking refund is not a counter refund"));
    }
    let row = data
        .get("row")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing counter refund in PMS response"))?;
    let got = req_id(row)?;
    if got != id {
        return Err(bad("counter refund id mismatch in PMS response"));
    }
    let opt = |key: &str| -> Result<Option<String>, PmsError> {
        match row.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_str()
                .map(|text| Some(text.to_owned()))
                .ok_or_else(|| bad("malformed counter refund in PMS response")),
        }
    };
    let amount_minor = req_int_of(row, "amount_minor", "counter refund amount")?;
    if amount_minor < 0 {
        return Err(bad("malformed counter refund in PMS response"));
    }
    let refund_amount_minor = match row.get("refund_amount_minor") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_i64()
                .filter(|amount| *amount >= 0)
                .ok_or_else(|| bad("malformed counter refund in PMS response"))?,
        ),
    };
    Ok(CounterRefund {
        id: got,
        property_id: req_text(row, &["property_id"], true, "counter refund property")?
            .to_owned(),
        guest_account_id: req_text(
            row,
            &["guest_account_id"],
            true,
            "counter refund guest account",
        )?
        .to_owned(),
        amount_minor,
        refund_amount_minor,
        refund_state: req_text(row, &["refund_state"], true, "counter refund state")?
            .to_owned(),
        last_error: opt("last_error")?,
        refund_reason: opt("refund_reason")?,
        payer_email: opt("payer_email")?,
    })
}

fn request_of(row: &Value) -> Result<ServiceRequest, PmsError> {
    if !row.is_object() {
        return Err(bad("malformed service request in PMS response"));
    }
    let text = req_text(row, &["text"], true, "service request text")?;
    if text.trim().chars().count() > 500 {
        return Err(bad("malformed service request in PMS response"));
    }
    let state = req_text(row, &["state"], true, "service request state")?;
    if !SERVICE_STATES.contains(&state) {
        return Err(bad("malformed service request in PMS response"));
    }
    Ok(ServiceRequest {
        id: req_text(row, &["id"], true, "service request id")?.to_owned(),
        text: text.to_owned(),
        state: state.to_owned(),
    })
}

fn requests_of(data: &Value) -> Result<Vec<ServiceRequest>, PmsError> {
    match data.get("serviceRequests") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            if list.len() > 100 {
                return Err(bad("malformed service requests in PMS response"));
            }
            let mut out = Vec::with_capacity(list.len());
            for row in list {
                out.push(request_of(row)?);
            }
            Ok(out)
        }
        Some(_) => Err(bad("malformed service requests in PMS response")),
    }
}

fn guest_of(row: &Value) -> Result<Guest, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    Ok(Guest {
        id,
        name: req_text(data, &["name"], true, "guest name")?.to_owned(),
        email: opt_text_of(data, "email", "guest email")?,
        phone: opt_text_of(data, "phone", "guest phone")?,
        nationality: opt_text_of(data, "nationality", "guest nationality")?,
        document_ref: opt_text_of(data, "documentRef", "guest document reference")?,
        notes: opt_text_of(data, "notes", "guest notes")?,
        preferred_language: opt_text_of(data, "preferredLanguage", "guest language")?,
        room_preference: opt_text_of(data, "roomPreference", "guest room preference")?,
        requests: requests_of(data)?,
    })
}

fn directory_of(snapshot: &Value) -> Result<Vec<Guest>, PmsError> {
    let mut guests = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "guest" {
            guests.push(guest_of(row)?);
        }
    }
    Ok(guests)
}

fn guest_name_of(guests: &[GuestOption], guest_id: &str) -> String {
    guests
        .iter()
        .find(|guest| guest.id == guest_id)
        .map(|guest| guest.name.clone())
        .unwrap_or_else(|| guest_id.to_owned())
}

fn reservation_of(
    row: &Value,
    guests: &[GuestOption],
) -> Result<Reservation, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    let guest_id = req_text(data, &["guestId"], true, "reservation guest")?.to_owned();
    Ok(Reservation {
        guest_name: guest_name_of(guests, &guest_id),
        id,
        number: req_text(data, &["number"], true, "reservation number")?.to_owned(),
        guest_id,
        source: opt_text_of(data, "source", "reservation source")?,
        state: req_text(data, &["state"], true, "reservation state")?.to_owned(),
        external_ref: opt_text_of(data, "externalRef", "reservation reference")?,
        group_name: opt_text_of(data, "groupName", "reservation group")?,
        campaign_code: opt_text_of(data, "campaignCode", "reservation campaign")?,
        notes: opt_text_of(data, "notes", "reservation notes")?,
        has_booking_policy: !matches!(data.get("bookingPolicy"), None | Some(Value::Null)),
    })
}

fn reservations_of(
    snapshot: &Value,
    guests: &[GuestOption],
) -> Result<Vec<Reservation>, PmsError> {
    let mut reservations = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "reservation" {
            reservations.push(reservation_of(row, guests)?);
        }
    }
    Ok(reservations)
}

fn room_type_of(row: &Value) -> Result<RoomTypeOption, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    Ok(RoomTypeOption {
        id,
        name: req_text(data, &["name"], true, "room type name")?.to_owned(),
        capacity: req_int_of(data, "capacity", "room type capacity")?,
    })
}

fn room_types_of(snapshot: &Value) -> Result<Vec<RoomTypeOption>, PmsError> {
    let mut types = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "room_type" {
            types.push(room_type_of(row)?);
        }
    }
    Ok(types)
}

fn rate_of(row: &Value) -> Result<RateOption, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    let active = match data.get("active") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err(bad("malformed rate active in PMS response")),
    };
    Ok(RateOption {
        id,
        name: req_text(data, &["name"], true, "rate name")?.to_owned(),
        type_id: req_text(data, &["typeId"], true, "rate room type")?.to_owned(),
        active,
    })
}

fn rates_of(snapshot: &Value) -> Result<Vec<RateOption>, PmsError> {
    let mut rates = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? == "rate" {
            rates.push(rate_of(row)?);
        }
    }
    Ok(rates)
}

fn stays_for_reservation(
    snapshot: &Value,
    reservation_id: &str,
    permissions: &[String],
) -> Result<Vec<Stay>, PmsError> {
    let mut stays = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? != "stay" {
            continue;
        }
        let data = req_data(row)?;
        if opt_text_of(data, "reservationId", "stay reservation")? != reservation_id {
            continue;
        }
        let currency =
            currency_of(snapshot).ok_or_else(|| bad("missing currency in PMS response"))?;
        stays.push(stay_of(row, &currency, permissions)?);
    }
    Ok(stays)
}

fn rooms_page_of(body: &str) -> Result<RoomPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(RoomPage {
            items: Vec::new(),
            next_cursor: None,
        });
    };
    let meta = meta_of(snapshot)?;
    let items = page_of(rooms_of(snapshot)?, &meta, |room| room.id.as_str())?;
    Ok(RoomPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
    })
}

fn stays_page_of(body: &str) -> Result<StayPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(StayPage {
            items: Vec::new(),
            next_cursor: None,
        });
    };
    let meta = meta_of(snapshot)?;
    let permissions = permissions_of(&data)?;
    let items = page_of(stays_of(snapshot, &permissions)?, &meta, |stay| stay.id.as_str())?;
    Ok(StayPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
    })
}

fn housekeeping_suffix(filter: &RoomFilter, cursor: Option<&str>) -> Result<String, PmsError> {
    let mut params = vec!["section=housekeeping".to_owned()];
    if !filter.status.is_empty() {
        params.push(format!("status={}", escape(&filter.status)));
    }
    if !filter.q.is_empty() {
        params.push(format!("q={}", escape(&filter.q)));
    }
    if !filter.building.is_empty() {
        params.push(format!("building={}", escape(&filter.building)));
    }
    if !filter.floor.is_empty() {
        params.push(format!("floor={}", escape(&filter.floor)));
    }
    if let Some(type_id) = &filter.type_id {
        params.push(format!("typeId={}", escape(type_id)));
    }
    if let Some(from) = &filter.from {
        params.push(format!("from={}", escape(from)));
    }
    if let Some(to) = &filter.to {
        params.push(format!("to={}", escape(to)));
    }
    if let Some(page) = page_param(cursor)? {
        params.push(format!("page={page}"));
    }
    Ok(suffix("/rooms", params))
}

fn list_suffix(section: &str, status: &str, q: &str, from: &Option<String>, to: &Option<String>, cursor: Option<&str>, extra: &[&str]) -> Result<String, PmsError> {
    let mut params = vec![
        "view=list".to_owned(),
        format!("section={section}"),
    ];
    for item in extra {
        params.push((*item).to_owned());
    }
    if !status.is_empty() {
        params.push(format!("status={}", escape(status)));
    }
    if !q.is_empty() {
        params.push(format!("q={}", escape(q)));
    }
    if let Some(from) = from {
        params.push(format!("from={}", escape(from)));
    }
    if let Some(to) = to {
        params.push(format!("to={}", escape(to)));
    }
    if let Some(page) = page_param(cursor)? {
        params.push(format!("page={page}"));
    }
    Ok(format!("?{}", params.join("&")))
}

fn section_suffix(section: &str, cursor: Option<&str>, extra: &[&str]) -> Result<String, PmsError> {
    list_suffix(section, "", "", &None, &None, cursor, extra)
}

fn housekeeping_page_of(body: &str) -> Result<HousekeepingPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(HousekeepingPage {
            items: Vec::new(),
            next_cursor: None,
            rooms: Vec::new(),
            blocks: Vec::new(),
            staff: Vec::new(),
            permissions: Vec::new(),
            user_id: String::new(),
            business_date: String::new(),
            property_state: String::new(),
        });
    };
    let meta = meta_of(snapshot)?;
    let rooms = rooms_of(snapshot)?;
    let _ = page_of(rooms.clone(), &meta, |room| room.id.as_str())?;
    let items = tasks_of(snapshot)?;
    let (business_date, property_state) = property_view_of(snapshot)?;
    Ok(HousekeepingPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
        rooms,
        blocks: blocks_of(snapshot)?,
        staff: staff_of(&data)?,
        permissions: permissions_of(&data)?,
        user_id: user_id_of(&data)?,
        business_date,
        property_state,
    })
}

fn night_page_of(body: &str) -> Result<NightAuditPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(NightAuditPage {
            items: Vec::new(),
            next_cursor: None,
            business_date: String::new(),
            property_state: String::new(),
            currency: String::new(),
            permissions: Vec::new(),
            day_controls: None,
        });
    };
    let meta = meta_of(snapshot)?;
    let items = page_of(nights_of(snapshot)?, &meta, |night| night.id.as_str())?;
    let (business_date, property_state) = property_view_of(snapshot)?;
    Ok(NightAuditPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
        business_date,
        property_state,
        currency: currency_of(snapshot).unwrap_or_default(),
        permissions: permissions_of(&data)?,
        day_controls: day_controls_of(&data)?,
    })
}

fn cashier_page_of(body: &str) -> Result<CashierPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(CashierPage {
            items: Vec::new(),
            next_cursor: None,
            permissions: Vec::new(),
            user_id: String::new(),
            business_date: String::new(),
            property_state: String::new(),
            currency: String::new(),
            staff: Vec::new(),
        });
    };
    let meta = meta_of(snapshot)?;
    let items = page_of(shifts_of(snapshot)?, &meta, |shift| shift.id.as_str())?;
    let (business_date, property_state) = property_view_of(snapshot)?;
    Ok(CashierPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
        permissions: permissions_of(&data)?,
        user_id: user_id_of(&data)?,
        business_date,
        property_state,
        currency: currency_of(snapshot).unwrap_or_default(),
        staff: staff_of(&data)?,
    })
}

fn today_of(body: &str) -> Result<TodayView, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        let business_date = req_text(&data, &["defaultDate"], false, "business date")?.to_owned();
        return Ok(TodayView {
            business_date,
            property_state: String::new(),
            currency: String::new(),
            permissions: permissions_of(&data)?,
            rooms: Vec::new(),
            stays: Vec::new(),
            tasks: Vec::new(),
            accounts: Vec::new(),
            guests: Vec::new(),
        });
    };
    let (business_date, property_state) = property_view_of(snapshot)?;
    let permissions = permissions_of(&data)?;
    let currency = currency_of(snapshot).unwrap_or_default();
    Ok(TodayView {
        business_date,
        property_state,
        currency,
        rooms: rooms_of(snapshot)?,
        stays: stays_of(snapshot, &permissions)?,
        tasks: tasks_of(snapshot)?,
        accounts: accounts_of(snapshot, can_financial(&permissions))?,
        guests: guests_of(snapshot)?,
        permissions,
    })
}

fn reservations_page_of(body: &str) -> Result<ReservationPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(ReservationPage {
            items: Vec::new(),
            next_cursor: None,
            stays: Vec::new(),
            guests: Vec::new(),
            room_types: Vec::new(),
            rates: Vec::new(),
            blocks: Vec::new(),
            permissions: Vec::new(),
            business_date: String::new(),
            property_state: String::new(),
        });
    };
    let meta = meta_of(snapshot)?;
    let guests = guests_of(snapshot)?;
    let permissions = permissions_of(&data)?;
    let items = page_of(
        reservations_of(snapshot, &guests)?,
        &meta,
        |reservation| reservation.id.as_str(),
    )?;
    let (business_date, property_state) = property_view_of(snapshot)?;
    Ok(ReservationPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
        stays: stays_of(snapshot, &permissions)?,
        guests,
        room_types: room_types_of(snapshot)?,
        rates: rates_of(snapshot)?,
        blocks: blocks_of(snapshot)?,
        permissions,
        business_date,
        property_state,
    })
}

fn accounts_page_of(body: &str) -> Result<GuestAccountPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(GuestAccountPage {
            items: Vec::new(),
            next_cursor: None,
            permissions: Vec::new(),
        });
    };
    let meta = meta_of(snapshot)?;
    let permissions = permissions_of(&data)?;
    let items = page_of(
        accounts_of(snapshot, can_financial(&permissions))?,
        &meta,
        |account| account.id.as_str(),
    )?;
    Ok(GuestAccountPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
        permissions,
    })
}

fn correction_of(row: &Value, currency: &str) -> Result<ChargeCorrection, PmsError> {
    if !row.is_object() {
        return Err(bad("malformed charge correction in PMS response"));
    }
    let version = req_int_of(row, "version", "correction version")?;
    if version < 1 {
        return Err(bad("malformed correction version in PMS response"));
    }
    Ok(ChargeCorrection {
        id: req_text(row, &["id"], true, "correction id")?.to_owned(),
        entry_id: req_text(row, &["entry_id"], true, "correction entry")?.to_owned(),
        guest_account_id: req_text(row, &["guest_account_id"], true, "correction guest account")?
            .to_owned(),
        status: req_text(row, &["status"], true, "correction status")?.to_owned(),
        version,
        reason: opt_text_of(row, "reason", "correction reason")?,
        requested_by: req_text(row, &["requested_by"], true, "correction requester")?.to_owned(),
        entry_kind: opt_text_of(row, "entry_kind", "correction entry kind")?,
        entry_description: opt_text_of(row, "entry_description", "correction entry description")?,
        entry_total_minor: req_int_of(row, "entry_total", "correction entry total")?,
        currency: currency.to_owned(),
    })
}

fn corrections_of(data: &Value, currency: &str) -> Result<Vec<ChargeCorrection>, PmsError> {
    match data.get("chargeCorrections") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            if list.len() > 100 {
                return Err(bad("malformed charge corrections in PMS response"));
            }
            let mut out = Vec::with_capacity(list.len());
            for row in list {
                out.push(correction_of(row, currency)?);
            }
            Ok(out)
        }
        Some(_) => Err(bad("malformed charge corrections in PMS response")),
    }
}

fn corrections_page_of(body: &str) -> Result<ChargeCorrectionPage, PmsError> {
    let data = data_of(body)?;
    let permissions = permissions_of(&data)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(ChargeCorrectionPage {
            items: Vec::new(),
            permissions,
            user_id: String::new(),
            property_state: String::new(),
            currency: String::new(),
        });
    };
    let (_, property_state) = property_view_of(snapshot)?;
    let currency = currency_of(snapshot).unwrap_or_default().to_owned();
    Ok(ChargeCorrectionPage {
        items: corrections_of(&data, &currency)?,
        permissions,
        user_id: user_id_of(&data)?,
        property_state,
        currency,
    })
}

fn transfer_of(row: &Value) -> Result<TransferRequest, PmsError> {
    if !row.is_object() {
        return Err(bad("malformed bank transfer in PMS response"));
    }
    let version = req_int_of(row, "version", "transfer version")?;
    if version < 1 {
        return Err(bad("malformed transfer version in PMS response"));
    }
    Ok(TransferRequest {
        id: req_text(row, &["id"], true, "transfer id")?.to_owned(),
        guest_account_id: req_text(row, &["guest_account_id"], true, "transfer guest account")?
            .to_owned(),
        shift_id: req_text(row, &["shift_id"], true, "transfer shift")?.to_owned(),
        kind: req_text(row, &["kind"], true, "transfer kind")?.to_owned(),
        business_date: req_text(row, &["business_date"], true, "transfer date")?.to_owned(),
        currency: req_text(row, &["currency"], true, "transfer currency")?.to_owned(),
        amount_minor: req_int_of(row, "amount_minor", "transfer amount")?,
        reference: req_text(row, &["reference"], true, "transfer reference")?.to_owned(),
        state: req_text(row, &["state"], true, "transfer state")?.to_owned(),
        version,
        recorded_by: req_text(row, &["recorded_by"], true, "transfer recorder")?.to_owned(),
    })
}

fn transfers_of(data: &Value) -> Result<Vec<TransferRequest>, PmsError> {
    match data.get("transferRequests") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            if list.len() > 100 {
                return Err(bad("malformed bank transfers in PMS response"));
            }
            let mut out = Vec::with_capacity(list.len());
            for row in list {
                out.push(transfer_of(row)?);
            }
            Ok(out)
        }
        Some(_) => Err(bad("malformed bank transfers in PMS response")),
    }
}

fn bank_evidence_of(row: &Value) -> Result<BankEvidence, PmsError> {
    if !row.is_object() {
        return Err(bad("malformed bank evidence in PMS response"));
    }
    let version = req_int_of(row, "version", "bank transaction version")?;
    if version < 1 {
        return Err(bad("malformed bank transaction version in PMS response"));
    }
    Ok(BankEvidence {
        id: req_text(row, &["id"], true, "bank transaction id")?.to_owned(),
        transaction_date: req_text(
            row,
            &["transaction_date"],
            true,
            "bank transaction date",
        )?
        .to_owned(),
        external_id: req_text(row, &["external_id"], true, "bank reference")?.to_owned(),
        amount_minor: req_int_of(row, "amount_minor", "bank transaction amount")?,
        currency: req_text(row, &["currency"], true, "bank transaction currency")?.to_owned(),
        version,
    })
}

fn bank_evidence_list(data: &Value) -> Result<Vec<BankEvidence>, PmsError> {
    match data.get("transferBankEvidence") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            if list.len() > 100 {
                return Err(bad("malformed bank evidence in PMS response"));
            }
            let mut out = Vec::with_capacity(list.len());
            for row in list {
                out.push(bank_evidence_of(row)?);
            }
            Ok(out)
        }
        Some(_) => Err(bad("malformed bank evidence in PMS response")),
    }
}

fn transfers_page_of(body: &str) -> Result<TransferPage, PmsError> {
    let data = data_of(body)?;
    let permissions = permissions_of(&data)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(TransferPage {
            items: Vec::new(),
            bank_evidence: Vec::new(),
            permissions,
            user_id: String::new(),
            business_date: String::new(),
            property_state: String::new(),
            currency: String::new(),
        });
    };
    let (business_date, property_state) = property_view_of(snapshot)?;
    let currency = currency_of(snapshot).unwrap_or_default().to_owned();
    Ok(TransferPage {
        items: transfers_of(&data)?,
        bank_evidence: bank_evidence_list(&data)?,
        permissions,
        user_id: user_id_of(&data)?,
        business_date,
        property_state,
        currency,
    })
}

fn guests_page_of(body: &str) -> Result<GuestPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(GuestPage {
            items: Vec::new(),
            next_cursor: None,
            permissions: permissions_of(&data)?,
            property_state: String::new(),
        });
    };
    let meta = meta_of(snapshot)?;
    let (_, property_state) = property_view_of(snapshot)?;
    let items = page_of(directory_of(snapshot)?, &meta, |guest| guest.id.as_str())?;
    Ok(GuestPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
        permissions: permissions_of(&data)?,
        property_state,
    })
}

fn inventory_page_of(body: &str) -> Result<InventoryPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(InventoryPage {
            items: Vec::new(),
            next_cursor: None,
            movements: Vec::new(),
            lost_items: Vec::new(),
            rooms: Vec::new(),
            accounts: Vec::new(),
            guests: Vec::new(),
            permissions: permissions_of(&data)?,
            business_date: String::new(),
            property_state: String::new(),
            currency: String::new(),
        });
    };
    let meta = meta_of(snapshot)?;
    let permissions = permissions_of(&data)?;
    let items = page_of(items_of(snapshot)?, &meta, |item| item.id.as_str())?;
    let (business_date, property_state) = property_view_of(snapshot)?;
    Ok(InventoryPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
        movements: movements_of(snapshot)?,
        lost_items: lost_items_of(snapshot)?,
        rooms: rooms_of(snapshot)?,
        accounts: accounts_of(snapshot, can_financial(&permissions))?,
        guests: guests_of(snapshot)?,
        permissions,
        business_date,
        property_state,
        currency: currency_of(snapshot).unwrap_or_default(),
    })
}

fn cfg_text(data: &Value, key: &str, what: &str) -> Result<String, PmsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(value) => value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| bad(&format!("malformed {what} in PMS response"))),
    }
}

fn cfg_bool(data: &Value, key: &str, what: &str) -> Result<bool, PmsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| bad(&format!("malformed {what} in PMS response"))),
    }
}

fn cfg_opt_text(data: &Value, key: &str, what: &str) -> Result<Option<String>, PmsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(|text| Some(text.to_owned()))
            .ok_or_else(|| bad(&format!("malformed {what} in PMS response"))),
    }
}

fn cfg_accounts(data: &Value) -> Result<Vec<(String, String)>, PmsError> {
    let accounts = match data.get("accounts") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_object()
                .ok_or_else(|| bad("malformed control accounts in PMS response"))?,
        ),
    };
    let mut out = Vec::with_capacity(ACCOUNT_KEYS.len());
    for key in ACCOUNT_KEYS {
        let value = match accounts {
            None => String::new(),
            Some(map) => cfg_text(&Value::Object(map.clone()), key, "control account")?,
        };
        out.push((key.to_owned(), value));
    }
    Ok(out)
}

fn cfg_nested_prepared(
    data: &Value,
    key: &str,
    what: &str,
) -> Result<(bool, String), PmsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok((false, String::new())),
        Some(value) => {
            if !value.is_object() {
                return Err(bad(&format!("malformed {what} in PMS response")));
            }
            Ok((true, cfg_text(value, "preparedBy", what)?))
        }
    }
}

fn booking_images_of(value: Option<&Value>) -> Result<Vec<BookingImage>, PmsError> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            if list.len() > 12 {
                return Err(bad("malformed booking images in PMS response"));
            }
            let mut out = Vec::with_capacity(list.len());
            for image in list {
                if !image.is_object() {
                    return Err(bad("malformed booking image in PMS response"));
                }
                let publication_id = req_text(image, &["publicationId"], true, "image")?;
                if !valid_id(publication_id) {
                    return Err(bad("malformed booking image in PMS response"));
                }
                let alt = req_text(image, &["alt"], true, "image description")?;
                if alt.trim().is_empty() || alt.chars().count() > 500 {
                    return Err(bad("malformed booking image in PMS response"));
                }
                out.push(BookingImage {
                    publication_id: publication_id.to_owned(),
                    alt: alt.to_owned(),
                });
            }
            Ok(out)
        }
        Some(_) => Err(bad("malformed booking images in PMS response")),
    }
}

fn booking_settings_of(config: &Value) -> Result<BookingSettings, PmsError> {
    let booking = match config.get("booking") {
        None | Some(Value::Null) => return Ok(BookingSettings::default()),
        Some(value) if value.is_object() => value,
        Some(_) => return Err(bad("malformed booking settings in PMS response")),
    };
    let cancellation_days = match booking.get("cancellationDays") {
        None | Some(Value::Null) => 1,
        Some(Value::Number(value)) => {
            let days = value
                .as_i64()
                .ok_or_else(|| bad("malformed cancellation days in PMS response"))?;
            if !(0..=365).contains(&days) {
                return Err(bad("malformed cancellation days in PMS response"));
            }
            days
        }
        Some(_) => return Err(bad("malformed cancellation days in PMS response")),
    };
    let room_content = match booking.get("roomContent") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => {
            if list.len() > 200 {
                return Err(bad("malformed booking room content in PMS response"));
            }
            let mut out = Vec::with_capacity(list.len());
            for entry in list {
                if !entry.is_object() {
                    return Err(bad("malformed booking room content in PMS response"));
                }
                let type_id = req_text(entry, &["typeId"], true, "room content type")?;
                if !valid_id(type_id) {
                    return Err(bad("malformed booking room content in PMS response"));
                }
                let size_sqm = match entry.get("sizeSqm") {
                    None | Some(Value::Null) => None,
                    Some(Value::Number(value)) => {
                        let size = value
                            .as_f64()
                            .ok_or_else(|| bad("malformed booking room size in PMS response"))?;
                        if !size.is_finite() || size <= 0.0 || size > 10_000.0 {
                            return Err(bad("malformed booking room size in PMS response"));
                        }
                        Some(size)
                    }
                    Some(_) => return Err(bad("malformed booking room size in PMS response")),
                };
                out.push(BookingRoomContent {
                    type_id: type_id.to_owned(),
                    description: cfg_text(entry, "description", "room description")?,
                    images: booking_images_of(entry.get("images"))?,
                    beds: cfg_opt_text(entry, "beds", "bed configuration")?,
                    size_sqm,
                    amenities: cfg_opt_text(entry, "amenities", "amenities")?,
                });
            }
            out
        }
        Some(_) => return Err(bad("malformed booking room content in PMS response")),
    };
    let rate_ids = match booking.get("rateIds") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => {
            if list.len() > 200 {
                return Err(bad("malformed booking rates in PMS response"));
            }
            let mut out: Vec<String> = Vec::new();
            for value in list {
                let id = value
                    .as_str()
                    .ok_or_else(|| bad("malformed booking rates in PMS response"))?;
                if !valid_id(id) {
                    return Err(bad("malformed booking rates in PMS response"));
                }
                if !out.iter().any(|existing| existing == id) {
                    out.push(id.to_owned());
                }
            }
            out
        }
        Some(_) => return Err(bad("malformed booking rates in PMS response")),
    };
    Ok(BookingSettings {
        published: cfg_bool(booking, "published", "booking published")?,
        description: cfg_text(booking, "description", "booking description")?,
        address: cfg_text(booking, "address", "booking address")?,
        contact_email: cfg_text(booking, "contactEmail", "booking contact email")?,
        contact_phone: cfg_text(booking, "contactPhone", "booking contact phone")?,
        cancellation_days,
        cancellation_time: cfg_text(booking, "cancellationTime", "cancellation deadline")?,
        images: booking_images_of(booking.get("images"))?,
        room_content,
        rate_ids,
    })
}

fn rate_markets_of(snapshot: &Value) -> Result<Vec<(String, String)>, PmsError> {
    let mut out = Vec::new();
    for row in records_of(snapshot)? {
        if row_kind(row)? != "rate" {
            continue;
        }
        let id = req_id(row)?;
        let data = req_data(row)?;
        let market = match data.get("market") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(value)) => value.clone(),
            Some(_) => return Err(bad("malformed rate market in PMS response")),
        };
        out.push((id, market));
    }
    Ok(out)
}

fn booking_page_of(body: &str) -> Result<BookingSettingsPage, PmsError> {
    let data = data_of(body)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(BookingSettingsPage {
            booking: BookingSettings::default(),
            rate_markets: Vec::new(),
        });
    };
    let property = snapshot
        .get("property")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing property in PMS response"))?;
    let config = match property.get("config") {
        None | Some(Value::Null) => Value::Object(serde_json::Map::new()),
        Some(value) if value.is_object() => value.clone(),
        Some(_) => return Err(bad("malformed hotel configuration in PMS response")),
    };
    Ok(BookingSettingsPage {
        booking: booking_settings_of(&config)?,
        rate_markets: rate_markets_of(snapshot)?,
    })
}

fn property_settings_of(snapshot: &Value) -> Result<PropertySettings, PmsError> {
    let property = snapshot
        .get("property")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing property in PMS response"))?;
    let (id, version) = property_id_version(snapshot)?;
    let config = match property.get("config") {
        None | Some(Value::Null) => Value::Object(serde_json::Map::new()),
        Some(value) if value.is_object() => value.clone(),
        Some(_) => return Err(bad("malformed hotel configuration in PMS response")),
    };
    let (booking_fees_prepared, booking_fees_prepared_by) =
        cfg_nested_prepared(&config, "bookingFees", "booking fees")?;
    let (online_prepared, online_prepared_by) =
        cfg_nested_prepared(&config, "onlineAccounting", "online accounting")?;
    Ok(PropertySettings {
        id,
        branch_id: req_text(property, &["branchId"], false, "branch")?.to_owned(),
        name: req_text(property, &["name"], false, "hotel name")?.to_owned(),
        business_date: req_text(property, &["businessDate"], true, "business date")?.to_owned(),
        state: req_text(property, &["state"], false, "property state")?.to_owned(),
        version,
        country: cfg_text(&config, "country", "country")?,
        currency: cfg_text(&config, "currency", "currency")?,
        timezone: cfg_text(&config, "timezone", "timezone")?,
        check_in: cfg_text(&config, "checkIn", "check-in time")?,
        check_out: cfg_text(&config, "checkOut", "check-out time")?,
        cancellation_policy: cfg_text(&config, "cancellationPolicy", "cancellation policy")?,
        chart_id: cfg_text(&config, "chartId", "chart")?,
        accounts: cfg_accounts(&config)?,
        tax_bps: req_int_of(&config, "taxBps", "tax rate")?,
        service_bps: req_int_of(&config, "serviceBps", "service rate")?,
        tax_inclusive: cfg_bool(&config, "taxInclusive", "tax inclusive")?,
        advance_tax: cfg_bool(&config, "advanceTax", "advance tax")?,
        prepared_by: cfg_text(&config, "preparedBy", "account configurator")?,
        approved_by: cfg_opt_text(&config, "approvedBy", "account approver")?,
        booking_fees_prepared,
        booking_fees_prepared_by,
        online_prepared,
        online_prepared_by,
    })
}

fn properties_of(data: &Value) -> Result<Vec<PropertySummary>, PmsError> {
    match data.get("properties") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            let mut out = Vec::with_capacity(list.len());
            for row in list {
                if !row.is_object() {
                    return Err(bad("malformed hotel summary in PMS response"));
                }
                out.push(PropertySummary {
                    id: req_text(row, &["id"], true, "hotel id")?.to_owned(),
                    name: opt_text_of(row, "name", "hotel name")?,
                    branch_id: opt_text_of(row, "branchId", "branch")?,
                    state: opt_text_of(row, "state", "property state")?,
                    business_date: opt_text_of(row, "businessDate", "business date")?,
                });
            }
            Ok(out)
        }
        Some(_) => Err(bad("malformed hotel summaries in PMS response")),
    }
}

fn opt_bool_of(data: &Value, key: &str, what: &str) -> Result<bool, PmsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| bad(&format!("malformed {what} in PMS response"))),
    }
}

fn booking_readiness_of(data: &Value) -> Result<BookingReadiness, PmsError> {
    match data.get("bookingReadiness") {
        None | Some(Value::Null) => Ok(BookingReadiness {
            email: false,
            accounting: false,
            online_accounting: false,
            fees: false,
            connect: false,
        }),
        Some(value) if value.is_object() => Ok(BookingReadiness {
            email: opt_bool_of(value, "email", "booking email readiness")?,
            accounting: opt_bool_of(value, "accounting", "booking accounting readiness")?,
            online_accounting: opt_bool_of(
                value,
                "onlineAccounting",
                "online accounting readiness",
            )?,
            fees: opt_bool_of(value, "fees", "booking fees readiness")?,
            connect: opt_bool_of(value, "connect", "booking connect readiness")?,
        }),
        Some(_) => Err(bad("malformed booking readiness in PMS response")),
    }
}

fn settings_page_of(body: &str) -> Result<SettingsPage, PmsError> {
    let data = data_of(body)?;
    let default_date = req_text(&data, &["defaultDate"], false, "default date")?.to_owned();
    let properties = properties_of(&data)?;
    let readiness = str_list_of(&data, "readiness", "readiness")?;
    let booking_readiness = booking_readiness_of(&data)?;
    let can_manage_setup = opt_bool_of(&data, "canManageSetup", "setup permission")?;
    let permissions = permissions_of(&data)?;
    let user_id = user_id_of(&data)?;
    let Some(snapshot) = snapshot_of(&data)? else {
        return Ok(SettingsPage {
            properties,
            property: None,
            room_types: Vec::new(),
            rooms: Vec::new(),
            rates: Vec::new(),
            readiness,
            booking_readiness,
            can_manage_setup,
            permissions,
            user_id,
            default_date,
        });
    };
    Ok(SettingsPage {
        properties,
        property: Some(property_settings_of(snapshot)?),
        room_types: room_types_of(snapshot)?,
        rooms: rooms_of(snapshot)?,
        rates: rates_of(snapshot)?,
        readiness,
        booking_readiness,
        can_manage_setup,
        permissions,
        user_id,
        default_date,
    })
}

fn booking_email_of(row: &Value) -> Result<BookingEmail, PmsError> {
    if !row.is_object() {
        return Err(bad("malformed booking email in PMS response"));
    }
    let attempts = match row.get("attempts") {
        None | Some(Value::Null) => 0,
        Some(value) => value
            .as_i64()
            .ok_or_else(|| bad("malformed booking email attempts in PMS response"))?,
    };
    let last_error = match row.get("last_error").or_else(|| row.get("lastError")) {
        None | Some(Value::Null) => String::new(),
        Some(value) => value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| bad("malformed booking email error in PMS response"))?,
    };
    Ok(BookingEmail {
        id: req_text(row, &["id"], true, "booking email id")?.to_owned(),
        reservation_id: req_text(
            row,
            &["reservation_id", "reservationId"],
            false,
            "booking email reservation",
        )?
        .to_owned(),
        state: req_text(row, &["state"], true, "booking email state")?.to_owned(),
        attempts,
        last_error,
    })
}

fn booking_emails_of(body: &str) -> Result<Vec<BookingEmail>, PmsError> {
    let data = data_of(body)?;
    match data.get("bookingDelivery") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => list.iter().map(booking_email_of).collect(),
        Some(_) => Err(bad("malformed booking delivery in PMS response")),
    }
}

fn settings_suffix(property_id: Option<&str>) -> Result<String, PmsError> {
    match property_id {
        None => Ok("?view=setup".to_owned()),
        Some(id) => {
            if id.trim().is_empty()
                || id.chars().count() > 200
                || id.chars().any(char::is_control)
            {
                Err(PmsError::Invalid("choose a valid hotel".into()))
            } else {
                Ok(format!("?view=setup&property={}", escape(id)))
            }
        }
    }
}

fn property_receipt(data: &Value, expect_property: Option<&str>) -> Result<(), PmsError> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed hotel receipt in PMS response"))?;
    let property_id = data
        .get("propertyId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed hotel receipt in PMS response"))?;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .filter(|version| *version >= 1)
        .ok_or_else(|| bad("malformed hotel receipt in PMS response"))?;
    let _ = version;
    if id != property_id {
        return Err(bad("malformed hotel receipt in PMS response"));
    }
    if let Some(expected) = expect_property {
        if property_id != expected {
            return Err(bad("malformed hotel receipt in PMS response"));
        }
    }
    Ok(())
}

fn block_receipt(
    data: &Value,
    property_id: &str,
    property_version: i64,
    expect_id: Option<&str>,
) -> Result<(), PmsError> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed block receipt in PMS response"))?;
    let receipt_property = data
        .get("propertyId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed block receipt in PMS response"))?;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed block receipt in PMS response"))?;
    if receipt_property != property_id || version != property_version + 1 {
        return Err(bad("malformed block receipt in PMS response"));
    }
    if let Some(expected) = expect_id {
        if id != expected {
            return Err(bad("malformed block receipt in PMS response"));
        }
    }
    Ok(())
}

fn reservation_receipt(
    data: &Value,
    property_id: &str,
    property_version: i64,
    expect_id: Option<&str>,
) -> Result<(), PmsError> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed reservation receipt in PMS response"))?;
    let receipt_property = data
        .get("propertyId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed reservation receipt in PMS response"))?;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed reservation receipt in PMS response"))?;
    if receipt_property != property_id || version != property_version + 1 {
        return Err(bad("malformed reservation receipt in PMS response"));
    }
    if let Some(expected) = expect_id {
        if id != expected {
            return Err(bad("malformed reservation receipt in PMS response"));
        }
    }
    Ok(())
}

fn room_receipt(
    data: &Value,
    property_id: &str,
    property_version: i64,
    expect_id: Option<&str>,
) -> Result<(), PmsError> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed room receipt in PMS response"))?;
    let receipt_property = data
        .get("propertyId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed room receipt in PMS response"))?;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed room receipt in PMS response"))?;
    if receipt_property != property_id || version != property_version + 1 {
        return Err(bad("malformed room receipt in PMS response"));
    }
    if let Some(expected) = expect_id {
        if id != expected {
            return Err(bad("malformed room receipt in PMS response"));
        }
    }
    Ok(())
}

fn setup_receipt(
    data: &Value,
    property_id: &str,
    property_version: i64,
    expect_id: Option<&str>,
) -> Result<(), PmsError> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed setup receipt in PMS response"))?;
    let receipt_property = data
        .get("propertyId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed setup receipt in PMS response"))?;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed setup receipt in PMS response"))?;
    if receipt_property != property_id || version != property_version + 1 {
        return Err(bad("malformed setup receipt in PMS response"));
    }
    if let Some(expected) = expect_id {
        if id != expected {
            return Err(bad("malformed setup receipt in PMS response"));
        }
    }
    Ok(())
}

fn correction_request_receipt(
    data: &Value,
    property_id: &str,
    property_version: i64,
) -> Result<(), PmsError> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value) && value.starts_with("pms-correction-"))
        .ok_or_else(|| bad("malformed correction receipt in PMS response"))?;
    let _ = id;
    let receipt_property = data
        .get("propertyId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed correction receipt in PMS response"))?;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed correction receipt in PMS response"))?;
    let status = data
        .get("status")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("malformed correction receipt in PMS response"))?;
    let correction_version = data
        .get("correctionVersion")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed correction receipt in PMS response"))?;
    if receipt_property != property_id
        || version != property_version + 1
        || status != "pending"
        || correction_version != 1
    {
        return Err(bad("malformed correction receipt in PMS response"));
    }
    Ok(())
}

fn correction_review_receipt(
    data: &Value,
    property_id: &str,
    property_version: i64,
    correction_id: &str,
    expected_version: i64,
    approve: bool,
) -> Result<(), PmsError> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed correction receipt in PMS response"))?;
    let receipt_property = data
        .get("propertyId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed correction receipt in PMS response"))?;
    let status = data
        .get("status")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("malformed correction receipt in PMS response"))?;
    let correction_version = data
        .get("correctionVersion")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed correction receipt in PMS response"))?;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed correction receipt in PMS response"))?;
    let want_status = if approve { "approved" } else { "rejected" };
    if id != correction_id
        || receipt_property != property_id
        || version != property_version + 1
        || status != want_status
        || correction_version != expected_version + 1
    {
        return Err(bad("malformed correction receipt in PMS response"));
    }
    match data.get("reversalEntryId") {
        Some(Value::String(value)) if approve && valid_id(value) => {}
        None | Some(Value::Null) if !approve => {}
        _ => return Err(bad("malformed correction receipt in PMS response")),
    }
    Ok(())
}

fn transfer_receipt(
    data: &Value,
    property_id: &str,
    want_property_version: i64,
    expect_id: Option<&str>,
    want_state: &str,
    want_transfer_version: i64,
    want_bank: Option<&str>,
) -> Result<(), PmsError> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed transfer receipt in PMS response"))?;
    let receipt_property = data
        .get("propertyId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed transfer receipt in PMS response"))?;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed transfer receipt in PMS response"))?;
    let state = data
        .get("state")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("malformed transfer receipt in PMS response"))?;
    let transfer_version = data
        .get("transferVersion")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed transfer receipt in PMS response"))?;
    if receipt_property != property_id
        || version != want_property_version
        || state != want_state
        || transfer_version != want_transfer_version
    {
        return Err(bad("malformed transfer receipt in PMS response"));
    }
    if let Some(expected) = expect_id {
        if id != expected {
            return Err(bad("malformed transfer receipt in PMS response"));
        }
    }
    if let Some(expected) = want_bank {
        let bank = data
            .get("bankTransactionId")
            .and_then(Value::as_str)
            .filter(|value| valid_id(value))
            .ok_or_else(|| bad("malformed transfer receipt in PMS response"))?;
        let entry = data
            .get("entryId")
            .and_then(Value::as_str)
            .filter(|value| valid_id(value))
            .ok_or_else(|| bad("malformed transfer receipt in PMS response"))?;
        let _ = entry;
        if bank != expected {
            return Err(bad("malformed transfer receipt in PMS response"));
        }
    }
    Ok(())
}

fn charge_receipt(
    data: &Value,
    property_id: &str,
    property_version: i64,
    account_id: &str,
) -> Result<(), PmsError> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed charge receipt in PMS response"))?;
    let _ = id;
    let receipt_account = data
        .get("accountId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed charge receipt in PMS response"))?;
    let receipt_property = data
        .get("propertyId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed charge receipt in PMS response"))?;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed charge receipt in PMS response"))?;
    if receipt_account != account_id
        || receipt_property != property_id
        || version != property_version + 1
    {
        return Err(bad("malformed charge receipt in PMS response"));
    }
    data.get("state")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed charge receipt in PMS response"))?;
    req_int_of(data, "due", "charge due")?;
    req_int_of(data, "advance", "charge advance")?;
    req_int_of(data, "deposit", "charge deposit")?;
    Ok(())
}

fn stay_receipt(
    data: &Value,
    property_id: &str,
    property_version: i64,
    stay_id: &str,
) -> Result<(), PmsError> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed checkout receipt in PMS response"))?;
    let receipt_property = data
        .get("propertyId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed checkout receipt in PMS response"))?;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed checkout receipt in PMS response"))?;
    if id != stay_id || receipt_property != property_id || version != property_version + 1 {
        return Err(bad("malformed checkout receipt in PMS response"));
    }
    Ok(())
}

fn night_receipt(
    data: &Value,
    property_id: &str,
    property_version: i64,
    night_id: Option<&str>,
) -> Result<(), PmsError> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed night audit receipt in PMS response"))?;
    let receipt_property = data
        .get("propertyId")
        .and_then(Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(|| bad("malformed night audit receipt in PMS response"))?;
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("malformed night audit receipt in PMS response"))?;
    if receipt_property != property_id || version != property_version + 1 {
        return Err(bad("malformed night audit receipt in PMS response"));
    }
    if let Some(want) = night_id {
        if id != want {
            return Err(bad("malformed night audit receipt in PMS response"));
        }
    }
    Ok(())
}

fn req_bool_of(data: &Value, key: &str, what: &str) -> Result<bool, PmsError> {
    data.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| bad(&format!("missing {what} in PMS response")))
}

fn opt_string_of(data: &Value, key: &str, what: &str) -> Result<Option<String>, PmsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(|text| Some(text.to_owned()))
            .ok_or_else(|| bad(&format!("malformed {what} in PMS response"))),
    }
}

fn report_totals_of(data: &Value) -> Result<ReportTotals, PmsError> {
    let totals = data
        .get("totals")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing report totals in PMS response"))?;
    Ok(ReportTotals {
        capacity: req_int_of(totals, "capacity", "report capacity")?,
        sold: req_int_of(totals, "sold", "report sold rooms")?,
        room_revenue: req_int_of(totals, "roomRevenue", "report room revenue")?,
        net_revenue: req_int_of(totals, "netRevenue", "report net revenue")?,
        tax: req_int_of(totals, "tax", "report tax")?,
        refunds: req_int_of(totals, "refunds", "report refunds")?,
        cancellations: req_int_of(totals, "cancellations", "report cancellations")?,
        no_shows: req_int_of(totals, "noShows", "report no-shows")?,
        occupancy: totals
            .get("occupancy")
            .and_then(Value::as_f64)
            .ok_or_else(|| bad("missing report occupancy in PMS response"))?,
        adr: req_int_of(totals, "adr", "report ADR")?,
        revpar: req_int_of(totals, "revpar", "report RevPAR")?,
    })
}

fn report_day_of(row: &Value) -> Result<ReportDay, PmsError> {
    if !row.is_object() {
        return Err(bad("malformed report day in PMS response"));
    }
    Ok(ReportDay {
        date: req_text(row, &["date"], true, "report day date")?.to_owned(),
        capacity: req_int_of(row, "capacity", "report capacity")?,
        sold: req_int_of(row, "sold", "report sold rooms")?,
        room_revenue: req_int_of(row, "roomRevenue", "report room revenue")?,
        net_revenue: req_int_of(row, "netRevenue", "report net revenue")?,
        tax: req_int_of(row, "tax", "report tax")?,
        refunds: req_int_of(row, "refunds", "report refunds")?,
        cancellations: req_int_of(row, "cancellations", "report cancellations")?,
        no_shows: req_int_of(row, "noShows", "report no-shows")?,
    })
}

fn report_days_of(data: &Value, from: &str, to: &str) -> Result<Vec<ReportDay>, PmsError> {
    let rows = data
        .get("days")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing report days in PMS response"))?;
    let mut days = Vec::with_capacity(rows.len());
    for row in rows {
        days.push(report_day_of(row)?);
    }
    let (Some(first), Some(last)) = (parse_day(from), parse_day(to)) else {
        return Err(bad("malformed report range in PMS response"));
    };
    if days.len() != (last - first + 1) as usize {
        return Err(bad("report days do not cover the range"));
    }
    let mut previous: Option<i64> = None;
    for day in &days {
        let Some(current) = parse_day(&day.date) else {
            return Err(bad("malformed report day date in PMS response"));
        };
        if current < first || current > last || previous.is_some_and(|value| current <= value) {
            return Err(bad("report days do not cover the range"));
        }
        previous = Some(current);
    }
    Ok(days)
}

fn pace_point_of(value: Option<&Value>) -> Result<Option<PacePoint>, PmsError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(point) if !point.is_object() => Err(bad("malformed report pace in PMS response")),
        Some(point) => Ok(Some(PacePoint {
            as_of: req_text(point, &["asOf"], true, "pace time")?.to_owned(),
            coverage_since: opt_string_of(point, "coverageSince", "pace coverage")?,
            covered: req_bool_of(point, "covered", "pace coverage flag")?,
            reservations: req_int_of(point, "reservations", "pace reservations")?,
            room_nights: req_int_of(point, "roomNights", "pace room nights")?,
            quoted_total: req_int_of(point, "quotedTotal", "pace quoted total")?,
        })),
    }
}

fn pace_of(data: &Value) -> Result<ReportPace, PmsError> {
    let pace = data
        .get("pace")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing report pace in PMS response"))?;
    let pickup = match pace.get("netPickup") {
        None | Some(Value::Null) => None,
        Some(value) if !value.is_object() => {
            return Err(bad("malformed report pace pickup in PMS response"));
        }
        Some(value) => Some(PacePickup {
            reservations: req_int_of(value, "reservations", "pace pickup reservations")?,
            room_nights: req_int_of(value, "roomNights", "pace pickup room nights")?,
            quoted_total: req_int_of(value, "quotedTotal", "pace pickup quoted total")?,
        }),
    };
    Ok(ReportPace {
        current: pace_point_of(pace.get("current"))?,
        previous: pace_point_of(pace.get("previous"))?,
        net_pickup: pickup,
    })
}

fn channel_of(row: &Value) -> Result<ChannelReport, PmsError> {
    if !row.is_object() {
        return Err(bad("malformed report channel in PMS response"));
    }
    Ok(ChannelReport {
        source: req_text(row, &["source"], true, "channel source")?.to_owned(),
        reservations: req_int_of(row, "reservations", "channel reservations")?,
        room_nights: req_int_of(row, "roomNights", "channel room nights")?,
        quoted_total: req_int_of(row, "quotedTotal", "channel quoted total")?,
        cancelled: req_int_of(row, "cancelled", "channel cancellations")?,
        no_shows: req_int_of(row, "noShows", "channel no-shows")?,
        recent_pickup: req_int_of(row, "recentPickup", "channel pickup")?,
        unknown_creation: req_int_of(row, "unknownCreation", "channel unknown creation")?,
    })
}

fn range_report_of(
    data: &Value,
    property_id: &str,
    from: &str,
    to: &str,
) -> Result<RangeReport, PmsError> {
    let property = data
        .get("property")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing report hotel in PMS response"))?;
    let got_id = req_text(property, &["id"], true, "report hotel id")?;
    if got_id != property_id {
        return Err(bad("mismatched hotel id in PMS response"));
    }
    let got_from = req_text(data, &["from"], true, "report start")?;
    let got_to = req_text(data, &["to"], true, "report end")?;
    if got_from != from || got_to != to {
        return Err(bad("mismatched report range in PMS response"));
    }
    let flow = data
        .get("flow")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing report flow in PMS response"))?;
    let balances = data
        .get("balances")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing report balances in PMS response"))?;
    let finance = data
        .get("financeBalances")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing report finance balances in PMS response"))?;
    let night = data
        .get("nightAudit")
        .filter(|value| value.is_object())
        .ok_or_else(|| bad("missing report night audit in PMS response"))?;
    let channels = data
        .get("channels")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing report channels in PMS response"))?;
    let mut channel_rows = Vec::with_capacity(channels.len());
    for row in channels {
        channel_rows.push(channel_of(row)?);
    }
    Ok(RangeReport {
        property_id: got_id.to_owned(),
        property_name: req_text(property, &["name"], false, "report hotel name")?.to_owned(),
        branch_id: req_text(property, &["branchId"], true, "report branch")?.to_owned(),
        property_state: req_text(property, &["state"], true, "report hotel state")?.to_owned(),
        business_date: req_text(data, &["businessDate"], true, "report business date")?
            .to_owned(),
        property_business_date: req_text(property, &["businessDate"], true, "hotel business date")?
            .to_owned(),
        currency: req_text(data, &["currency"], true, "report currency")?.to_owned(),
        from: got_from.to_owned(),
        to: got_to.to_owned(),
        days: report_days_of(data, from, to)?,
        totals: report_totals_of(data)?,
        flow: ReportFlow {
            arrivals: req_int_of(flow, "arrivals", "report arrivals")?,
            departures: req_int_of(flow, "departures", "report departures")?,
            in_house: req_int_of(flow, "inHouse", "report in-house stays")?,
        },
        balances: ReportBalances {
            source: req_text(balances, &["source"], true, "report balance source")?.to_owned(),
            due: req_int_of(balances, "due", "report balances due")?,
            advance: req_int_of(balances, "advance", "report balances advance")?,
            deposit: req_int_of(balances, "deposit", "report balances deposit")?,
            total_accounts: req_int_of(balances, "totalAccounts", "report total accounts")?,
            open_accounts: req_int_of(balances, "openAccounts", "report open accounts")?,
            credit_accounts: req_int_of(balances, "creditAccounts", "report credit accounts")?,
            accounts_with_due: req_int_of(balances, "accountsWithDue", "report accounts with due")?,
        },
        finance_balances: FinanceBalances {
            receivable: req_int_of(finance, "receivable", "finance receivable")?,
            advance: req_int_of(finance, "advance", "finance advance")?,
            deposit: req_int_of(finance, "deposit", "finance deposit")?,
            refund_payable: req_int_of(finance, "refundPayable", "finance refund payable")?,
            unallocated: req_int_of(finance, "unallocated", "finance unallocated")?,
        },
        night_audit: NightSummary {
            business_date: req_text(night, &["businessDate"], true, "night audit date")?
                .to_owned(),
            night_state: opt_string_of(night, "nightState", "night audit state")?,
            job_state: opt_string_of(night, "jobState", "night job state")?,
            ready: req_bool_of(night, "ready", "night audit readiness")?,
            blockers: str_list_of(night, "blockers", "night audit blockers")?,
        },
        as_of: req_text(data, &["asOf"], true, "report observation time")?.to_owned(),
        pace: pace_of(data)?,
        channels: channel_rows,
    })
}

fn report_entry_of(row: &Value) -> Result<ReportEntry, PmsError> {
    let id = req_id(row)?;
    let data = req_data(row)?;
    let net = req_int_of(data, "net", "entry net")?;
    let service = req_int_of(data, "service", "entry service")?;
    let tax = req_int_of(data, "tax", "entry tax")?;
    let total = req_int_of(data, "total", "entry total")?;
    if net
        .checked_add(service)
        .and_then(|sum| sum.checked_add(tax))
        != Some(total)
    {
        return Err(bad("malformed entry total in PMS response"));
    }
    Ok(ReportEntry {
        id,
        account_id: req_text(data, &["guestAccountId"], true, "entry account")?.to_owned(),
        date: opt_text_of(data, "date", "entry date")?,
        description: opt_text_of(data, "description", "entry description")?,
        kind: req_text(data, &["kind"], true, "entry kind")?.to_owned(),
        reference: opt_text_of(data, "reference", "entry reference")?,
        total_minor: total,
    })
}

fn report_entries_of(body: &str) -> Result<ReportEntries, PmsError> {
    let data = data_of(body)?;
    let rows = data
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing report entry rows in PMS response"))?;
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        entries.push(report_entry_of(row)?);
    }
    Ok(ReportEntries {
        date: req_text(&data, &["date"], true, "report entry date")?.to_owned(),
        page: data
            .get("page")
            .and_then(Value::as_u64)
            .and_then(|page| u32::try_from(page).ok())
            .ok_or_else(|| bad("missing report page in PMS response"))?,
        rows: entries,
        has_next: req_bool_of(&data, "hasNext", "report entry next page flag")?,
    })
}

fn document_of(body: &str, want: &str) -> Result<Option<Document>, PmsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PmsError::Unavailable(error.to_string()))?;
    match root.get("document") {
        None => Err(bad("missing document in PMS response")),
        Some(Value::Null) => Ok(None),
        Some(row) if !row.is_object() => Err(bad("malformed document in PMS response")),
        Some(row) => {
            let id = req_text(row, &["id"], true, "document id")?;
            if id != want {
                return Err(bad("mismatched document id in PMS response"));
            }
            let created_at = req_int_of(row, "created_at", "document created time")?;
            if created_at < 0 {
                return Err(bad("malformed document in PMS response"));
            }
            Ok(Some(Document {
                id: id.to_owned(),
                property_id: req_text(row, &["property_id"], true, "document hotel")?.to_owned(),
                guest_account_id: req_text(row, &["guest_account_id"], true, "document account")?
                    .to_owned(),
                kind: req_text(row, &["kind"], true, "document type")?.to_owned(),
                finance_id: opt_string_of(row, "finance_id", "document finance link")?,
                snapshot_json: row
                    .get("snapshot_json")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| bad("missing document snapshot in PMS response"))?,
                created_at,
            }))
        }
    }
}

fn postings_of(body: &str) -> Result<Option<Vec<String>>, PmsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PmsError::Unavailable(error.to_string()))?;
    match root.get("postings") {
        None => Err(bad("missing postings in PMS response")),
        Some(Value::Null) => Ok(None),
        Some(Value::Array(rows)) => {
            let mut ids = Vec::with_capacity(rows.len());
            for row in rows {
                if !row.is_object() {
                    return Err(bad("malformed posting in PMS response"));
                }
                ids.push(req_text(row, &["journal_id"], true, "posting journal")?.to_owned());
            }
            Ok(Some(ids))
        }
        Some(_) => Err(bad("malformed postings in PMS response")),
    }
}

fn documents_of(body: &str, property_id: &str) -> Result<Vec<DocumentSummary>, PmsError> {
    let data = data_of(body)?;
    let permissions = permissions_of(&data)?;
    if !can_document_view(&permissions) {
        return Err(PmsError::Forbidden);
    }
    let Some(snapshot) = snapshot_of(&data)? else {
        return Err(bad("missing property in PMS response"));
    };
    let (pinned_id, _) = property_id_version(snapshot)?;
    if pinned_id != property_id {
        return Err(bad("mismatched document hotel in PMS response"));
    }
    match data.get("documents") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => {
            if list.len() > 200 {
                return Err(bad("malformed documents in PMS response"));
            }
            let mut out = Vec::with_capacity(list.len());
            for row in list {
                if !row.is_object() {
                    return Err(bad("malformed document in PMS response"));
                }
                let id = req_text(row, &["id"], true, "document id")?;
                let guest_account_id =
                    req_text(row, &["guest_account_id"], true, "document account")?;
                let kind = req_text(row, &["kind"], true, "document type")?;
                let created_at = req_int_of(row, "created_at", "document created time")?;
                if !valid_document_id(id)
                    || !valid_document_id(guest_account_id)
                    || kind.chars().count() > 200
                    || created_at < 0
                    || out.iter().any(|item: &DocumentSummary| item.id == id)
                {
                    return Err(bad("malformed document in PMS response"));
                }
                out.push(DocumentSummary {
                    id: id.to_owned(),
                    property_id: property_id.to_owned(),
                    guest_account_id: guest_account_id.to_owned(),
                    kind: kind.to_owned(),
                    created_at,
                });
            }
            Ok(out)
        }
        Some(_) => Err(bad("malformed documents in PMS response")),
    }
}

impl<T: Transport + Send + Sync> PmsPort for HttpPmsPort<T> {
    fn scope_stamp(&self) -> String {
        fn framed(out: &mut String, value: Option<&str>) {
            match value {
                Some(value) => {
                    out.push_str(&value.len().to_string());
                    out.push(':');
                    out.push_str(value);
                }
                None => out.push('-'),
            }
            out.push(';');
        }
        let mut base = format!("{}:{};", self.slug.len(), self.slug);
        if let Some(work) = &self.work {
            framed(&mut base, Some(if work.valid() { "1" } else { "0" }));
            framed(&mut base, work.company_id());
            framed(&mut base, work.company_slug());
            framed(&mut base, work.branch_slug());
            framed(&mut base, work.department_slug());
            framed(&mut base, work.role());
            framed(&mut base, work.user_id());
            base.push(';');
        }
        base.push_str(&ContextIdentity::stamp_with_user(
            &self.context,
            self.context_user.as_deref(),
        ));
        ContextIdentity::stamp_with_selector(&base, &self.send_headers())
    }

    fn list_rooms<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            let suffix = page_suffix("/rooms", cursor)?;
            let reply = self.get(&suffix)?;
            rooms_page_of(&reply.body)
        })
    }

    fn list_rooms_in<'a>(
        &'a self,
        filter: &'a RoomFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            let suffix = room_suffix(filter, cursor)?;
            let reply = self.get(&suffix)?;
            rooms_page_of(&reply.body)
        })
    }

    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>> {
        Box::pin(async move {
            if !valid_id(id) {
                return Err(PmsError::Invalid("room id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, id)? else {
                return Err(bad("selected room missing from PMS response"));
            };
            if row_kind(row)? != "room" {
                return Ok(None);
            }
            property_id_version(snapshot)?;
            let room = room_of(row)?;
            if room.id != id {
                return Err(bad("room id mismatch in PMS response"));
            }
            Ok(Some(room))
        })
    }

    fn list_stays<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        Box::pin(async move {
            let suffix = page_suffix("/front-desk", cursor)?;
            let reply = self.get(&suffix)?;
            stays_page_of(&reply.body)
        })
    }

    fn list_stays_in<'a>(
        &'a self,
        filter: &'a StayFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, StayPage> {
        Box::pin(async move {
            let suffix = stay_suffix(filter, cursor)?;
            let reply = self.get(&suffix)?;
            stays_page_of(&reply.body)
        })
    }

    fn get_stay<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Stay>> {
        Box::pin(async move {
            if !valid_id(id) {
                return Err(PmsError::Invalid("stay id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, id)? else {
                return Err(bad("selected stay missing from PMS response"));
            };
            if row_kind(row)? != "stay" {
                return Ok(None);
            }
            property_id_version(snapshot)?;
            let currency =
                currency_of(snapshot).ok_or_else(|| bad("missing currency in PMS response"))?;
            let permissions = permissions_of(&data)?;
            Ok(Some(stay_of(row, &currency, &permissions)?))
        })
    }

    fn get_folio<'a>(&'a self, stay_id: &'a str) -> Fut<'a, Option<Folio>> {
        Box::pin(async move {
            if stay_id.is_empty() {
                return Err(PmsError::Invalid("stay id is required".into()));
            }
            let Some(data) = self.detail_opt(stay_id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, stay_id)? else {
                return Err(bad("selected stay missing from PMS response"));
            };
            if row_kind(row)? != "stay" {
                return Ok(None);
            }
            folio_of(snapshot, &data, stay_id)
        })
    }

    fn list_guests<'a>(&'a self, stay_id: &'a str) -> Fut<'a, Vec<GuestOption>> {
        Box::pin(async move {
            if stay_id.is_empty() {
                return Err(PmsError::Invalid("stay id is required".into()));
            }
            let Some(data) = self.detail_opt(stay_id)? else {
                return Ok(Vec::new());
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(Vec::new());
            };
            let Some(row) = row_by_id(snapshot, stay_id)? else {
                return Err(bad("selected stay missing from PMS response"));
            };
            if row_kind(row)? != "stay" {
                return Ok(Vec::new());
            }
            let guest_id = req_text(req_data(row)?, &["guestId"], true, "guest")?.to_owned();
            let mut suffix = "?view=choices&kind=guest".to_owned();
            if guest_id.chars().count() <= 128 {
                suffix.push_str("&selectedId=");
                suffix.push_str(&escape(&guest_id));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(Vec::new());
            };
            guests_of(snapshot)
        })
    }

    fn stay_action<'a>(&'a self, intent: &'a StayIntent) -> Fut<'a, Value> {
        Box::pin(async move {
            let want = PendingIntent::Stay(intent.clone());
            let (body, property_id, property_version) = match self.pending_pin(&intent.key, &want)? {
                Some(pin) => {
                    let (property_id, property_version, _) = pin.facts.unwrap_or_default();
                    (pin.body, property_id, property_version)
                }
                None => {
                    let (property_id, property_version, stay_version) =
                        self.stay_facts(&intent.stay_id)?;
                    let command = build_stay_command(
                        &property_id,
                        property_version,
                        Some(stay_version),
                        intent,
                    )?;
                    let body = command.to_string();
                    self.store_pending(
                        &intent.key,
                        want,
                        body.clone(),
                        Some((property_id.clone(), property_version, Some(stay_version))),
                    );
                    (body, property_id, property_version)
                }
            };
            let reply = self.post_settled("", &body, &intent.key)?;
            self.mark_acked(&intent.key);
            let data = data_of(&reply.body)
                .map_err(|error| self.acked_error(&intent.key, error))?;
            if matches!(
                intent.action,
                StayAction::CheckIn
                    | StayAction::CheckOut { .. }
                    | StayAction::PreviewCheckout
            ) {
                stay_receipt(&data, &property_id, property_version, &intent.stay_id)
                    .map_err(|error| self.acked_error(&intent.key, error))?;
            }
            self.drop_pin(&intent.key);
            Ok(data)
        })
    }

    fn list_tasks_in<'a>(
        &'a self,
        filter: &'a RoomFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, HousekeepingPage> {
        Box::pin(async move {
            let suffix = housekeeping_suffix(filter, cursor)?;
            let reply = self.get(&suffix)?;
            housekeeping_page_of(&reply.body)
        })
    }

    fn get_task<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Task>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PmsError::Invalid("task id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, id)? else {
                return Err(bad("selected task missing from PMS response"));
            };
            if row_kind(row)? != "task" {
                return Ok(None);
            }
            Ok(Some(task_of(row)?))
        })
    }

    fn list_night_audits<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, NightAuditPage> {
        Box::pin(async move {
            let suffix = section_suffix("night-audit", cursor, &["dayControls=1"])?;
            let reply = self.get(&suffix)?;
            night_page_of(&reply.body)
        })
    }

    fn get_night<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Night>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PmsError::Invalid("night audit id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, id)? else {
                return Err(bad("selected night audit missing from PMS response"));
            };
            if row_kind(row)? != "night" {
                return Ok(None);
            }
            Ok(Some(night_of(row)?))
        })
    }

    fn list_cashier<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, CashierPage> {
        Box::pin(async move {
            let suffix = section_suffix("cashier", cursor, &[])?;
            let reply = self.get(&suffix)?;
            cashier_page_of(&reply.body)
        })
    }

    fn list_credits<'a>(&'a self) -> Fut<'a, CreditPage> {
        Box::pin(async move {
            let reply = self.get("")?;
            credit_page_of(&reply.body)
        })
    }

    fn get_shift<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Shift>> {
        Box::pin(async move {
            if !valid_id(id) {
                return Err(PmsError::Invalid("shift id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, id)? else {
                return Err(bad("selected shift missing from PMS response"));
            };
            if row_kind(row)? != "shift" {
                return Ok(None);
            }
            Ok(Some(shift_of(row)?))
        })
    }

    fn today<'a>(&'a self) -> Fut<'a, TodayView> {
        Box::pin(async move {
            let reply = self.get("?view=dashboard")?;
            today_of(&reply.body)
        })
    }

    fn list_reservations_in<'a>(
        &'a self,
        filter: &'a ReservationFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, ReservationPage> {
        Box::pin(async move {
            let suffix = list_suffix(
                "reservations",
                &filter.status,
                &filter.q,
                &filter.from,
                &filter.to,
                cursor,
                &[],
            )?;
            let reply = self.get(&suffix)?;
            reservations_page_of(&reply.body)
        })
    }

    fn get_reservation<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ReservationDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PmsError::Invalid("reservation id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, id)? else {
                return Err(bad("selected reservation missing from PMS response"));
            };
            if row_kind(row)? != "reservation" {
                return Ok(None);
            }
            let permissions = permissions_of(&data)?;
            let guests = guests_of(snapshot)?;
            let (property_id, property_version) = property_id_version(snapshot)?;
            let (business_date, _) = property_view_of(snapshot)?;
            let reservation_version = row
                .get("version")
                .and_then(Value::as_i64)
                .filter(|version| *version >= 1)
                .ok_or_else(|| bad("missing reservation version in PMS response"))?;
            Ok(Some(ReservationDetail {
                reservation: reservation_of(row, &guests)?,
                stays: stays_for_reservation(snapshot, id, &permissions)?,
                rooms: rooms_of(snapshot)?,
                permissions,
                property_id,
                property_version,
                reservation_version: Some(reservation_version),
                business_date,
                room_types: room_types_of(snapshot)?,
                rates: rates_of(snapshot)?,
            }))
        })
    }

    fn reservation_change<'a>(
        &'a self,
        command: &'a crate::booking::ChangeCommand,
        key: &'a str,
    ) -> Fut<'a, crate::booking::ChangeReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(PmsError::Invalid(
                    "this change cannot start safely on this device".to_owned(),
                ));
            }
            let want = PendingIntent::Reservation(command.clone());
            let body = match self.pending_pin(key, &want)? {
                Some(pin) => pin.body,
                None => {
                    let body = crate::booking::change_body(command).to_string();
                    self.store_pending(key, want, body.clone(), None);
                    body
                }
            };
            let reply = self.post_settled("/reservation", &body, key)?;
            self.mark_acked(key);
            let data =
                data_of(&reply.body).map_err(|error| self.acked_error(key, error))?;
            let receipt = crate::booking::receipt_of(
                &data,
                &command.request.reservation_id,
                &command.property_id,
                command.expected_version,
            )
            .map_err(|error| self.acked_error(key, error))?;
            self.drop_pin(key);
            Ok(receipt)
        })
    }

    fn list_guest_accounts_in<'a>(
        &'a self,
        filter: &'a AccountFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, GuestAccountPage> {
        Box::pin(async move {
            let suffix = list_suffix(
                "guest-accounts",
                &filter.status,
                &filter.q,
                &filter.from,
                &filter.to,
                cursor,
                &[],
            )?;
            let reply = self.get(&suffix)?;
            accounts_page_of(&reply.body)
        })
    }

    fn get_guest_account<'a>(&'a self, id: &'a str) -> Fut<'a, Option<GuestAccountDetail>> {
        Box::pin(async move {
            if !valid_id(id) {
                return Err(PmsError::Invalid("guest account id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, id)? else {
                return Err(bad("selected guest account missing from PMS response"));
            };
            if row_kind(row)? != "guest_account" {
                return Ok(None);
            }
            property_id_version(snapshot)?;
            let permissions = permissions_of(&data)?;
            let currency = currency_of(snapshot)
                .ok_or_else(|| bad("missing currency in PMS response"))?;
            let financial = can_financial(&permissions);
            let account = account_of(row, &currency, financial)?;
            let entries: Vec<Entry> = if financial {
                entries_of(snapshot)?
                    .into_iter()
                    .filter(|entry| entry.account_id == id)
                    .collect()
            } else {
                Vec::new()
            };
            Ok(Some(GuestAccountDetail { account, entries }))
        })
    }

    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Entry>> {
        Box::pin(async move {
            if !valid_id(id) {
                return Err(PmsError::Invalid("entry id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            if !can_financial(&permissions_of(&data)?) {
                return Ok(None);
            }
            entry_detail_of(snapshot, id)
        })
    }

    fn get_hotel_sources<'a>(
        &'a self,
        id: &'a str,
        metric: &'a str,
        business_date: &'a str,
        page: i64,
    ) -> Fut<'a, HotelSourcesPage> {
        Box::pin(async move {
            if !valid_id(id) {
                return Err(PmsError::Invalid("hotel id is required".into()));
            }
            if !HOTEL_METRICS.contains(&metric) {
                return Err(PmsError::Invalid("choose a hotel source metric".into()));
            }
            if parse_day(business_date).is_none() {
                return Err(PmsError::Invalid("choose a valid business date".into()));
            }
            if !(1..=100_000).contains(&page) {
                return Err(PmsError::Invalid("choose a valid hotel source page".into()));
            }
            if !slug(&self.slug) {
                return Err(PmsError::Invalid("holding slug is required".into()));
            }
            let work = self
                .work
                .as_ref()
                .filter(|work| work.valid() && !work.lease_expired(erpx_client::now_ms()))
                .ok_or_else(|| {
                    PmsError::Invalid("hotel sources need a company choice".into())
                })?;
            if work.department_slug().is_some() {
                return Err(PmsError::Forbidden);
            }
            let company = work
                .company_slug()
                .filter(|company| slug(company))
                .ok_or_else(|| {
                    PmsError::Invalid("hotel sources need a company choice".into())
                })?;
            let url = format!(
                "{}/api/v1/front/{}/{}/pms/home/hotel-sources/{}?metric={}&businessDate={}&page={}",
                self.base,
                escape(&self.slug),
                escape(company),
                escape(id),
                escape(metric),
                escape(business_date),
                page
            );
            let reply = self
                .transport
                .get(&url, &self.send_headers())
                .map_err(PmsError::Unavailable)?;
            if (200..300).contains(&reply.status) {
                return hotel_sources_of(&reply.body, id, metric, business_date, page);
            }
            let status = reply.status;
            Err(FetchError::Http {
                status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {status}")),
            }
            .into_error())
        })
    }

    fn get_hotel_record<'a>(
        &'a self,
        id: &'a str,
        property: &'a str,
    ) -> Fut<'a, Option<HotelSourceRow>> {
        Box::pin(async move {
            if !valid_id(id) {
                return Err(PmsError::Invalid("hotel record id is required".into()));
            }
            if !valid_id(property) {
                return Err(PmsError::Invalid("hotel id is required".into()));
            }
            if !slug(&self.slug) {
                return Err(PmsError::Invalid("holding slug is required".into()));
            }
            let work = self
                .work
                .as_ref()
                .filter(|work| work.valid() && !work.lease_expired(erpx_client::now_ms()))
                .ok_or_else(|| {
                    PmsError::Invalid("hotel record needs a company choice".into())
                })?;
            if work.department_slug().is_some() {
                return Err(PmsError::Forbidden);
            }
            let company = work
                .company_slug()
                .filter(|company| slug(company))
                .ok_or_else(|| {
                    PmsError::Invalid("hotel record needs a company choice".into())
                })?;
            let url = format!(
                "{}/api/v1/front/{}/{}/pms/home/hotel-record/{}?property={}",
                self.base,
                escape(&self.slug),
                escape(company),
                escape(id),
                escape(property)
            );
            let reply = self
                .transport
                .get(&url, &self.send_headers())
                .map_err(PmsError::Unavailable)?;
            if (200..300).contains(&reply.status) {
                return hotel_record_of(&reply.body, id, property);
            }
            let status = reply.status;
            let code = error_code(&reply.body);
            if status == 404 && code.as_deref() == Some("PMS_RECORD_NOT_FOUND") {
                return Ok(None);
            }
            Err(FetchError::Http {
                status,
                code,
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {status}")),
            }
            .into_error())
        })
    }

    fn get_cashier_record<'a>(
        &'a self,
        app: &'a str,
        kind: &'a str,
        section: &'a str,
        id: &'a str,
        property: &'a str,
        metric: &'a str,
        business_date: &'a str,
        page: i64,
    ) -> Fut<'a, Option<CashierRecord>> {
        Box::pin(async move {
            let target = cashier_record_target(app, kind, section)?;
            if !valid_id(id) {
                return Err(PmsError::Invalid("cashier record id is required".into()));
            }
            match target {
                CashierRecordTarget::HotelSources => self
                    .get_hotel_sources(id, metric, business_date, page)
                    .await
                    .map(|page| Some(CashierRecord::HotelSources(page))),
                CashierRecordTarget::HotelRecord => self
                    .get_hotel_record(id, property)
                    .await
                    .map(|record| record.map(CashierRecord::HotelRecord)),
                CashierRecordTarget::Stay | CashierRecordTarget::Entry => {
                    let Some(data) = self.detail_opt(id)? else {
                        return Ok(None);
                    };
                    let Some(snapshot) = snapshot_of(&data)? else {
                        return Ok(None);
                    };
                    let permissions = permissions_of(&data)?;
                    if !can_cashier_record(&permissions) {
                        return Ok(None);
                    }
                    match target {
                        CashierRecordTarget::Stay => {
                            let Some(row) = row_by_id(snapshot, id)? else {
                                return Err(bad("selected stay missing from PMS response"));
                            };
                            if row_kind(row)? != "stay" {
                                return Ok(None);
                            }
                            property_id_version(snapshot)?;
                            let currency = currency_of(snapshot)
                                .ok_or_else(|| bad("missing currency in PMS response"))?;
                            let stay = stay_of(row, &currency, &permissions)?;
                            Ok(Some(CashierRecord::Stay(stay)))
                        }
                        _ => Ok(entry_detail_of(snapshot, id)?.map(CashierRecord::Entry)),
                    }
                }
            }
        })
    }

    fn get_rooms_record<'a>(
        &'a self,
        app: &'a str,
        kind: &'a str,
        section: &'a str,
        id: &'a str,
        property: &'a str,
        metric: &'a str,
        business_date: &'a str,
        page: i64,
    ) -> Fut<'a, Option<RoomsRecord>> {
        Box::pin(async move {
            let target = rooms_record_route(app, kind, section)?;
            if !valid_id(id) {
                return Err(PmsError::Invalid("rooms record id is required".into()));
            }
            match target {
                RoomsRecordRoute::HotelSources => self
                    .get_hotel_sources(id, metric, business_date, page)
                    .await
                    .map(|page| Some(RoomsRecord::HotelSources(page))),
                RoomsRecordRoute::HotelRecord => self
                    .get_hotel_record(id, property)
                    .await
                    .map(|record| record.map(RoomsRecord::HotelRecord)),
                RoomsRecordRoute::Room | RoomsRecordRoute::Entry => {
                    let Some(data) = self.detail_opt(id)? else {
                        return Ok(None);
                    };
                    let Some(snapshot) = snapshot_of(&data)? else {
                        return Ok(None);
                    };
                    if !can_rooms_record(target, &permissions_of(&data)?) {
                        return Ok(None);
                    }
                    match target {
                        RoomsRecordRoute::Room => {
                            let Some(row) = row_by_id(snapshot, id)? else {
                                return Err(bad("selected room missing from PMS response"));
                            };
                            if row_kind(row)? != "room" {
                                return Ok(None);
                            }
                            property_id_version(snapshot)?;
                            let room = room_of(row)?;
                            if room.id != id {
                                return Err(bad("room id mismatch in PMS response"));
                            }
                            Ok(Some(RoomsRecord::Room(room)))
                        }
                        _ => Ok(entry_detail_of(snapshot, id)?.map(RoomsRecord::Entry)),
                    }
                }
            }
        })
    }

    fn get_push_settings<'a>(&'a self) -> Fut<'a, PushSettings> {
        Box::pin(async move {
            if self.context.is_none() || self.context_user.is_none() {
                return Err(PmsError::Invalid(
                    "Select an authorized PMS workspace.".into(),
                ));
            }
            let scoped = self.send_headers().iter().any(|(name, value)| {
                name.eq_ignore_ascii_case("x-erpx-context-session") && session_text(value)
            });
            if !scoped {
                return Err(PmsError::Invalid(
                    "Select an authorized PMS workspace.".into(),
                ));
            }
            let reply = self.get_push_reply()?;
            push_settings_of(&reply.body)
        })
    }

    fn get_front_desk_record<'a>(
        &'a self,
        app: &'a str,
        kind: &'a str,
        section: &'a str,
        id: &'a str,
        property: &'a str,
        metric: &'a str,
        business_date: &'a str,
        page: i64,
    ) -> Fut<'a, Option<FrontDeskRecord>> {
        Box::pin(async move {
            let target = front_desk_record_target(app, kind, section)?;
            if !valid_id(id) {
                return Err(PmsError::Invalid("front desk record id is required".into()));
            }
            match target {
                FrontDeskRecordTarget::HotelSources => self
                    .get_hotel_sources(id, metric, business_date, page)
                    .await
                    .map(|page| Some(FrontDeskRecord::HotelSources(page))),
                FrontDeskRecordTarget::HotelRecord => self
                    .get_hotel_record(id, property)
                    .await
                    .map(|record| record.map(FrontDeskRecord::HotelRecord)),
                FrontDeskRecordTarget::Stay | FrontDeskRecordTarget::Entry => {
                    let Some(data) = self.detail_opt(id)? else {
                        return Ok(None);
                    };
                    let Some(snapshot) = snapshot_of(&data)? else {
                        return Ok(None);
                    };
                    let permissions = permissions_of(&data)?;
                    if !can_front_desk_record(&permissions) {
                        return Ok(None);
                    }
                    match target {
                        FrontDeskRecordTarget::Stay => {
                            let Some(row) = row_by_id(snapshot, id)? else {
                                return Err(bad("selected stay missing from PMS response"));
                            };
                            if row_kind(row)? != "stay" {
                                return Ok(None);
                            }
                            property_id_version(snapshot)?;
                            let currency = currency_of(snapshot)
                                .ok_or_else(|| bad("missing currency in PMS response"))?;
                            let stay = stay_of(row, &currency, &permissions)?;
                            Ok(Some(FrontDeskRecord::Stay(stay)))
                        }
                        _ => Ok(entry_detail_of(snapshot, id)?.map(FrontDeskRecord::Entry)),
                    }
                }
            }
        })
    }

    fn get_housekeeping_record<'a>(
        &'a self,
        app: &'a str,
        kind: &'a str,
        section: &'a str,
        id: &'a str,
        property: &'a str,
        metric: &'a str,
        business_date: &'a str,
        page: i64,
    ) -> Fut<'a, Option<HousekeepingRecord>> {
        Box::pin(async move {
            let target = housekeeping_record_route(app, kind, section)?;
            if !valid_id(id) {
                return Err(PmsError::Invalid("housekeeping record id is required".into()));
            }
            match target {
                HousekeepingRecordRoute::HotelSources => self
                    .get_hotel_sources(id, metric, business_date, page)
                    .await
                    .map(|page| Some(HousekeepingRecord::HotelSources(page))),
                HousekeepingRecordRoute::HotelRecord => self
                    .get_hotel_record(id, property)
                    .await
                    .map(|record| record.map(HousekeepingRecord::HotelRecord)),
                HousekeepingRecordRoute::Task | HousekeepingRecordRoute::Entry => {
                    let Some(data) = self.detail_opt(id)? else {
                        return Ok(None);
                    };
                    let Some(snapshot) = snapshot_of(&data)? else {
                        return Ok(None);
                    };
                    if !can_housekeeping_record(target, &permissions_of(&data)?) {
                        return Ok(None);
                    }
                    match target {
                        HousekeepingRecordRoute::Task => {
                            let Some(row) = row_by_id(snapshot, id)? else {
                                return Err(bad("selected task missing from PMS response"));
                            };
                            if row_kind(row)? != "task" {
                                return Ok(None);
                            }
                            property_id_version(snapshot)?;
                            let task = task_of(row)?;
                            if task.id != id {
                                return Err(bad("task id mismatch in PMS response"));
                            }
                            Ok(Some(HousekeepingRecord::Task(task)))
                        }
                        _ => Ok(entry_detail_of(snapshot, id)?.map(HousekeepingRecord::Entry)),
                    }
                }
            }
        })
    }

    fn list_charge_corrections<'a>(&'a self) -> Fut<'a, ChargeCorrectionPage> {
        Box::pin(async move {
            let suffix = section_suffix("guest-accounts", None, &[])?;
            let reply = self.get(&suffix)?;
            corrections_page_of(&reply.body)
        })
    }

    fn list_refunds<'a>(&'a self) -> Fut<'a, Vec<Refund>> {
        Box::pin(async move {
            let suffix = section_suffix("guest-accounts", None, &[])?;
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(Vec::new());
            };
            refunds_of(snapshot)
        })
    }

    fn get_counter_refund<'a>(&'a self, id: &'a str) -> Fut<'a, Option<CounterRefund>> {
        Box::pin(async move {
            if !valid_id(id) {
                return Err(PmsError::Invalid("counter refund id is required".into()));
            }
            if self.slug.is_empty() {
                return Err(PmsError::Invalid("holding slug is required".into()));
            }
            if self
                .context
                .as_ref()
                .is_some_and(|context| context.branch().is_some() || context.department().is_some())
                || self.work.as_ref().is_some_and(|work| {
                    work.branch_slug().is_some() || work.department_slug().is_some()
                })
            {
                return Err(PmsError::Forbidden);
            }
            let url = format!(
                "{}/api/v1/holdings/{}/record-details?kind=pms_counter_refund&id={}",
                self.base,
                escape(&self.slug),
                escape(id)
            );
            let reply = self
                .transport
                .get(&url, &self.send_headers())
                .map_err(PmsError::Unavailable)?;
            if (200..300).contains(&reply.status) {
                let data = data_of(&reply.body)?;
                return Ok(Some(counter_refund_of(&data, id)?));
            }
            let status = reply.status;
            let code = error_code(&reply.body);
            if status == 404
                && code.as_deref().is_some_and(|code| {
                    matches!(code, "REFUND_NOT_FOUND" | "NOT_FOUND" | "PMS_RECORD_NOT_FOUND")
                })
            {
                return Ok(None);
            }
            Err(FetchError::Http {
                status,
                code,
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {status}")),
            }
            .into_error())
        })
    }

    fn list_transfers<'a>(&'a self) -> Fut<'a, TransferPage> {
        Box::pin(async move {
            let suffix = section_suffix("guest-accounts", None, &[])?;
            let reply = self.get(&suffix)?;
            transfers_page_of(&reply.body)
        })
    }

    fn list_guests_in<'a>(
        &'a self,
        filter: &'a GuestFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, GuestPage> {
        Box::pin(async move {
            let suffix = list_suffix("guests", "", &filter.q, &None, &None, cursor, &[])?;
            let reply = self.get(&suffix)?;
            guests_page_of(&reply.body)
        })
    }

    fn get_guest<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Guest>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PmsError::Invalid("guest id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, id)? else {
                return Ok(None);
            };
            if row_kind(row)? != "guest" {
                return Ok(None);
            }
            Ok(Some(guest_of(row)?))
        })
    }

    fn section_action<'a>(&'a self, intent: &'a SectionIntent) -> Fut<'a, Value> {
        Box::pin(async move {
            let want = PendingIntent::Section(intent.clone());
            let pinned = self.pending_pin(&intent.key, &want)?;
            let (property_id, property_version, record_version, body) = match pinned {
                Some(pin) => {
                    let (property_id, property_version, record_version) =
                        pin.facts.unwrap_or_default();
                    (property_id, property_version, record_version, pin.body)
                }
                None => {
                    let (property_id, property_version, record_version) =
                        if matches!(intent.action, SectionAction::PropertyCreate { .. }) {
                            (String::new(), 0, None)
                        } else {
                            match intent.action.target_kind() {
                                Some(kind) => {
                                    let target =
                                        intent.action.target_id().unwrap_or_default();
                                    self.record_facts(target, kind)?
                                }
                                None => {
                                    let suffix = match &intent.action {
                                        SectionAction::NightStart => {
                                            section_suffix(
                                                "night-audit",
                                                None,
                                                &["dayControls=1"],
                                            )?
                                        }
                                        SectionAction::ShiftOpen { .. }
                                        | SectionAction::CreditRequest { .. } => {
                                            section_suffix("cashier", None, &[])?
                                        }
                                        SectionAction::GuestSave { id: None, .. } => {
                                            section_suffix("guests", None, &[])?
                                        }
                                        SectionAction::GuestAccountCreate { .. }
                                        | SectionAction::ChargeCorrectionRequest { .. }
                                        | SectionAction::ChargeCorrectionReview { .. }
                                        | SectionAction::PaymentTransferCancel { .. }
                                        | SectionAction::PaymentTransferVerify { .. } => {
                                            section_suffix("guest-accounts", None, &[])?
                                        }
                                        SectionAction::RoomSave { id: None, .. } => {
                                            section_suffix("rooms", None, &[])?
                                        }
                                        SectionAction::RoomTypeSave { id: None, .. }
                                        | SectionAction::RateSave { id: None, .. } => {
                                            "?view=setup".to_owned()
                                        }
                                        SectionAction::ItemSave { id: None, .. }
                                        | SectionAction::LostSave { id: None, .. } => {
                                            section_suffix("inventory", None, &[])?
                                        }
                                        SectionAction::PropertySave { .. }
                                        | SectionAction::PropertyEnable
                                        | SectionAction::AccountingSave { .. }
                                        | SectionAction::AccountingApprove
                                        | SectionAction::AccountingBootstrap { .. }
                                        | SectionAction::BookingFeesPrepare { .. }
                                        | SectionAction::BookingFeesApprove
                                        | SectionAction::OnlineAccountingPrepare { .. }
                                        | SectionAction::OnlineAccountingApprove
                                        | SectionAction::BookingSave { .. }
                                        | SectionAction::BookingRetryEmail { .. } => {
                                            "?view=setup".to_owned()
                                        }
                                        _ => section_suffix("reservations", None, &[])?,
                                    };
                                    let (property_id, property_version) =
                                        self.property_facts(&suffix)?;
                                    (property_id, property_version, None)
                                }
                            }
                        };
                    let command = build_section_command(
                        &property_id,
                        property_version,
                        record_version,
                        intent,
                    )?;
                    let body = command.to_string();
                    self.store_pending(
                        &intent.key,
                        want,
                        body.clone(),
                        Some((
                            property_id.clone(),
                            property_version,
                            record_version,
                        )),
                    );
                    (property_id, property_version, record_version, body)
                }
            };
            let reply = self.post_settled("", &body, &intent.key)?;
            self.mark_acked(&intent.key);
            let data = data_of(&reply.body)
                .map_err(|error| self.acked_error(&intent.key, error))?;
            let checked = (|| -> Result<(), PmsError> {
            if matches!(intent.action, SectionAction::PropertyCreate { .. }) {
                property_receipt(&data, None)?;
            }
            if matches!(
                intent.action,
                SectionAction::PropertySave { .. }
                    | SectionAction::PropertyEnable
                    | SectionAction::AccountingSave { .. }
                    | SectionAction::AccountingApprove
                    | SectionAction::AccountingBootstrap { .. }
                    | SectionAction::BookingFeesPrepare { .. }
                    | SectionAction::BookingFeesApprove
                    | SectionAction::OnlineAccountingPrepare { .. }
                    | SectionAction::OnlineAccountingApprove
                    | SectionAction::BookingSave { .. }
                    | SectionAction::BookingRetryEmail { .. }
            ) {
                property_receipt(&data, Some(&property_id))?;
            }
            match &intent.action {
                SectionAction::BlockCreate { .. } => {
                    block_receipt(&data, &property_id, property_version, None)?;
                }
                SectionAction::BlockRelease { block_id } => {
                    block_receipt(
                        &data,
                        &property_id,
                        property_version,
                        Some(block_id),
                    )?;
                }
                SectionAction::RoomSave { id, .. } => {
                    room_receipt(&data, &property_id, property_version, id.as_deref())?;
                }
                SectionAction::RoomDnd { room_id, .. } => {
                    room_receipt(
                        &data,
                        &property_id,
                        property_version,
                        Some(room_id),
                    )?;
                }
                SectionAction::RoomObserve { room_id, .. } => {
                    room_receipt(
                        &data,
                        &property_id,
                        property_version,
                        Some(room_id),
                    )?;
                }
                SectionAction::RoomTypeSave { id, .. } => {
                    setup_receipt(&data, &property_id, property_version, id.as_deref())?;
                }
                SectionAction::RateSave { id, .. } => {
                    setup_receipt(&data, &property_id, property_version, id.as_deref())?;
                }
                SectionAction::RateCalendar { id, .. } => {
                    setup_receipt(&data, &property_id, property_version, Some(id))?;
                }
                SectionAction::ChargeAdd { account_id, .. } => {
                    charge_receipt(&data, &property_id, property_version, account_id)?;
                }
                SectionAction::NightStart => {
                    night_receipt(&data, &property_id, property_version, None)?;
                }
                SectionAction::NightResume { night_id } => {
                    night_receipt(&data, &property_id, property_version, Some(night_id))?;
                }
                SectionAction::ChargeCorrectionRequest { .. } => {
                    correction_request_receipt(&data, &property_id, property_version)?;
                }
                SectionAction::ChargeCorrectionReview {
                    correction_id,
                    expected_version,
                    approve,
                    ..
                } => {
                    correction_review_receipt(
                        &data,
                        &property_id,
                        property_version,
                        correction_id,
                        *expected_version,
                        *approve,
                    )?;
                }
                SectionAction::PaymentTransferRequest { .. } => {
                    transfer_receipt(
                        &data,
                        &property_id,
                        property_version,
                        None,
                        "pending",
                        1,
                        None,
                    )?;
                }
                SectionAction::PaymentTransferCancel {
                    transfer_id,
                    expected_version,
                } => {
                    transfer_receipt(
                        &data,
                        &property_id,
                        property_version,
                        Some(transfer_id),
                        "cancelled",
                        expected_version + 1,
                        None,
                    )?;
                }
                SectionAction::PaymentTransferVerify {
                    transfer_id,
                    expected_version,
                    bank_transaction_id,
                    ..
                } => {
                    transfer_receipt(
                        &data,
                        &property_id,
                        property_version + 1,
                        Some(transfer_id),
                        "verified",
                        expected_version + 1,
                        Some(bank_transaction_id),
                    )?;
                }
                SectionAction::ReservationCreate { .. } => {
                    reservation_receipt(&data, &property_id, property_version, None)?;
                }
                SectionAction::ReservationCancel { reservation_id, .. } => {
                    reservation_receipt(
                        &data,
                        &property_id,
                        property_version,
                        Some(reservation_id),
                    )?;
                }
                SectionAction::ReservationNoShow { reservation_id, .. } => {
                    reservation_receipt(
                        &data,
                        &property_id,
                        property_version,
                        Some(reservation_id),
                    )?;
                }
                _ => {}
            }
            Ok(())
            })();
            if let Err(error) = checked {
                return Err(self.acked_error(&intent.key, error));
            }
            self.drop_pin(&intent.key);
            Ok(data)
        })
    }

    fn list_inventory_in<'a>(
        &'a self,
        filter: &'a InventoryFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, InventoryPage> {
        Box::pin(async move {
            let suffix = list_suffix("inventory", "", &filter.q, &None, &None, cursor, &[])?;
            let reply = self.get(&suffix)?;
            inventory_page_of(&reply.body)
        })
    }

    fn get_item<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Item>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(PmsError::Invalid("item id is required".into()));
            }
            let Some(data) = self.detail_opt(id)? else {
                return Ok(None);
            };
            let Some(snapshot) = snapshot_of(&data)? else {
                return Ok(None);
            };
            let Some(row) = row_by_id(snapshot, id)? else {
                return Ok(None);
            };
            if row_kind(row)? != "item" {
                return Ok(None);
            }
            Ok(Some(item_of(row)?))
        })
    }

    fn report_range_in<'a>(&'a self, filter: &'a ReportFilter) -> Fut<'a, RangeReport> {
        Box::pin(async move {
            let suffix = format!(
                "/reports/range?property={}&from={}&to={}",
                escape(&filter.property_id),
                escape(&filter.from),
                escape(&filter.to)
            );
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            range_report_of(&data, &filter.property_id, &filter.from, &filter.to)
        })
    }

    fn report_entries_in<'a>(
        &'a self,
        filter: &'a ReportEntriesFilter,
    ) -> Fut<'a, ReportEntries> {
        Box::pin(async move {
            let suffix = format!(
                "/reports/entries?property={}&date={}&page={}",
                escape(&filter.property_id),
                escape(&filter.date),
                filter.page
            );
            let reply = self.get(&suffix)?;
            report_entries_of(&reply.body)
        })
    }

    fn get_document<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Document>> {
        Box::pin(async move {
            if !valid_document_id(id) {
                return Err(PmsError::Invalid("choose a valid document id".into()));
            }
            let suffix = format!("/native-documents/document?id={}", escape(id));
            let reply = self.get(&suffix)?;
            document_of(&reply.body, id)
        })
    }

    fn list_documents<'a>(&'a self, property_id: &'a str) -> Fut<'a, Vec<DocumentSummary>> {
        Box::pin(async move {
            if !valid_document_id(property_id) {
                return Err(PmsError::Invalid(
                    "choose a valid hotel for documents".into(),
                ));
            }
            let suffix = format!("?property={}", escape(property_id));
            let reply = self.get(&suffix)?;
            documents_of(&reply.body, property_id)
        })
    }

    fn list_document_postings<'a>(
        &'a self,
        property_id: &'a str,
        document_id: &'a str,
    ) -> Fut<'a, Option<Vec<String>>> {
        Box::pin(async move {
            if !valid_document_id(property_id) || !valid_document_id(document_id) {
                return Err(PmsError::Invalid("choose a valid document id".into()));
            }
            let suffix = format!(
                "/native-documents/postings?property={}&id={}",
                escape(property_id),
                escape(document_id)
            );
            let reply = self.get(&suffix)?;
            postings_of(&reply.body)
        })
    }

    fn get_settings<'a>(&'a self, property_id: Option<&'a str>) -> Fut<'a, SettingsPage> {
        Box::pin(async move {
            let suffix = settings_suffix(property_id)?;
            let reply = self.get(&suffix)?;
            let page = settings_page_of(&reply.body)?;
            if let Some(want) = property_id
                && let Some(property) = &page.property
                && property.id != want
            {
                return Err(bad("mismatched hotel id in PMS response"));
            }
            Ok(page)
        })
    }

    fn get_booking_settings<'a>(
        &'a self,
        property_id: Option<&'a str>,
    ) -> Fut<'a, BookingSettingsPage> {
        Box::pin(async move {
            let suffix = settings_suffix(property_id)?;
            let reply = self.get(&suffix)?;
            booking_page_of(&reply.body)
        })
    }

    fn list_booking_emails<'a>(
        &'a self,
        property_id: Option<&'a str>,
    ) -> Fut<'a, Vec<BookingEmail>> {
        Box::pin(async move {
            let suffix = settings_suffix(property_id)?;
            let reply = self.get(&suffix)?;
            booking_emails_of(&reply.body)
        })
    }

    fn list_import_batches<'a>(&'a self, property_id: &'a str) -> Fut<'a, Vec<ImportBatch>> {
        Box::pin(async move {
            if property_id.is_empty() || property_id.chars().count() > 160 || property_id.chars().any(char::is_control) {
                return Err(PmsError::Invalid("hotel id is required for import batches".into()));
            }
            let suffix = format!("/imports?property={}", escape(property_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            import_batches_of(&data)
        })
    }

    fn import_action<'a>(&'a self, intent: &'a ImportIntent) -> Fut<'a, Value> {
        Box::pin(async move {
            let want = PendingIntent::Import(intent.clone());
            let body = match self.pending_pin(&intent.key, &want)? {
                Some(pin) => pin.body,
                None => {
                    let command = build_import_body(intent)?;
                    let body = command.to_string();
                    self.store_pending(&intent.key, want, body.clone(), None);
                    body
                }
            };
            let reply = self.post_settled("/imports", &body, &intent.key)?;
            self.mark_acked(&intent.key);
            let data = data_of(&reply.body)
                .map_err(|error| self.acked_error(&intent.key, error))?;
            let checked = (|| -> Result<(), PmsError> {
            match &intent.action {
                ImportAction::Preview { definition } => {
                    import_preview_receipt(&data, definition)?;
                }
                ImportAction::Approve {
                    id,
                    expected_version,
                    ..
                } => {
                    import_decision_receipt(&data, id, *expected_version, "approved")?;
                }
                ImportAction::Apply {
                    id,
                    expected_version,
                    property_id,
                    property_version,
                } => {
                    import_apply_receipt(
                        &data,
                        id,
                        *expected_version,
                        property_id,
                        *property_version,
                    )?;
                }
            }
            Ok(())
            })();
            if let Err(error) = checked {
                return Err(self.acked_error(&intent.key, error));
            }
            self.drop_pin(&intent.key);
            Ok(data)
        })
    }

    fn front_access<'a>(
        &'a self,
        remembered: Option<&'a str>,
        choose: bool,
    ) -> Fut<'a, crate::screens::FrontAccess> {
        Box::pin(async move {
            let Some(session) = session_front_choice(self.work.as_ref(), &self.slug) else {
                return Ok(crate::screens::FrontAccess::Denied);
            };
            let location = session.location.as_str();
            Ok(scoped_front_access(
                std::slice::from_ref(&session.choice),
                std::slice::from_ref(&session.choice.id),
                remembered,
                &[location],
                choose,
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Rec {
        calls: Arc<Mutex<Vec<Vec<(String, String)>>>>,
    }

    impl Rec {
        fn record(&self, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(headers.to_vec());
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    impl Transport for Rec {
        fn get(&self, _url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.record(headers)
        }

        fn post(
            &self,
            _url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.record(headers)
        }

        fn patch(
            &self,
            _url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.record(headers)
        }
    }

    fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(held, _)| held.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    fn stale_headers() -> Vec<(String, String)> {
        [
            ("authorization", "Bearer test"),
            ("host", "acme.jesadakorn.com"),
            ("x-custom", "kept"),
            ("X-ERPX-CONTEXT-COMPANY", "stale-co"),
            ("x-erpx-context-company", "stale-co-2"),
            ("x-erpx-context-assignment", "stale-asg"),
            ("x-erpx-context-revision", "1"),
            ("x-erpx-context-assignment-version", "1"),
            ("x-erpx-workspace-branch", "stale-branch"),
            ("x-erpx-workspace-department", "stale-dept"),
            ("x-erpx-context-role", "stale-role"),
            ("x-erpx-context-roles", "stale-roles"),
            ("x-erpx-context-module", "stale-module"),
            ("x-erpx-context-destination", "stale-dest"),
            ("x-erpx-context-proof", "stale-proof"),
            ("x-erpx-requested-company", "stale-req"),
            ("x-erpx-context-user", "stale-user"),
            ("x-erpx-context-user", "stale-user-2"),
            ("X-ERPX-CONTEXT-RECORD", "stale-record"),
            ("x-erpx-context-record", "stale-record-2"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
    }

    #[test]
    fn send_headers_replaces_stale_authority_and_preserves_auth() {
        let rec = Rec::default();
        let context = Context::new("co2", "asg2", 11, 5, None, Some("ops".to_owned()))
            .expect("context");
        let port = HttpPmsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale_headers(),
            rec.clone(),
        )
        .with_context(context)
        .with_context_user("u-1");
        let reply = port.send("/rooms").ok().expect("send");
        assert_eq!(reply.status, 200);
        let calls = rec.calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 1);
        let sent = &calls[0];
        assert_eq!(values(sent, "x-erpx-context-company"), vec!["co2"]);
        assert_eq!(values(sent, "x-erpx-context-assignment"), vec!["asg2"]);
        assert_eq!(values(sent, "x-erpx-context-revision"), vec!["11"]);
        assert_eq!(
            values(sent, "x-erpx-context-assignment-version"),
            vec!["5"]
        );
        assert!(values(sent, "x-erpx-workspace-branch").is_empty());
        assert_eq!(values(sent, "x-erpx-workspace-department"), vec!["ops"]);
        assert!(values(sent, "x-erpx-context-role").is_empty());
        assert!(values(sent, "x-erpx-context-roles").is_empty());
        assert!(values(sent, "x-erpx-context-module").is_empty());
        assert!(values(sent, "x-erpx-context-destination").is_empty());
        assert!(values(sent, "x-erpx-context-proof").is_empty());
        assert!(values(sent, "x-erpx-requested-company").is_empty());
        assert!(values(sent, "x-erpx-context-record").is_empty());
        assert_eq!(values(sent, "x-erpx-context-user"), vec!["u-1"]);
        assert_eq!(values(sent, "authorization"), vec!["Bearer test"]);
        assert_eq!(values(sent, "host"), vec!["acme.jesadakorn.com"]);
        assert_eq!(values(sent, "x-custom"), vec!["kept"]);
        assert_eq!(values(sent, "accept"), vec!["application/json"]);

        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", stale_headers(), Rec::default());
        let sent = port.send_headers();
        assert!(values(&sent, "x-erpx-context-company").is_empty());
        assert!(values(&sent, "x-erpx-workspace-branch").is_empty());
        assert!(values(&sent, "x-erpx-workspace-department").is_empty());
        assert!(values(&sent, "x-erpx-context-role").is_empty());
        assert!(values(&sent, "x-erpx-requested-company").is_empty());
        assert!(values(&sent, "x-erpx-context-module").is_empty());
        assert!(values(&sent, "x-erpx-context-record").is_empty());
        assert_eq!(values(&sent, "authorization"), vec!["Bearer test"]);
    }

    #[test]
    fn post_strips_stale_record_and_identity_and_appends_fresh() {
        let rec = Rec::default();
        let context = Context::new("co2", "asg2", 11, 5, None, Some("ops".to_owned()))
            .expect("context");
        let mut headers = stale_headers();
        headers.push(("content-type".to_owned(), "text/plain".to_owned()));
        headers.push(("Idempotency-Key".to_owned(), "stale-key".to_owned()));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", headers, rec.clone())
            .with_context(context)
            .with_context_user("u-1");
        let reply = port.post("/rooms", "{}", "fresh-key").expect("post");
        assert_eq!(reply.status, 200);
        let calls = rec.calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 1);
        let sent = &calls[0];
        assert!(values(sent, "x-erpx-context-record").is_empty());
        assert!(values(sent, "x-erpx-context-role").is_empty());
        assert!(values(sent, "x-erpx-context-roles").is_empty());
        assert!(values(sent, "x-erpx-context-module").is_empty());
        assert!(values(sent, "x-erpx-context-destination").is_empty());
        assert!(values(sent, "x-erpx-context-proof").is_empty());
        assert!(values(sent, "x-erpx-requested-company").is_empty());
        assert_eq!(values(sent, "x-erpx-context-company"), vec!["co2"]);
        assert_eq!(values(sent, "x-erpx-context-user"), vec!["u-1"]);
        assert_eq!(values(sent, "authorization"), vec!["Bearer test"]);
        assert_eq!(values(sent, "content-type"), vec!["application/json"]);
        assert_eq!(values(sent, "idempotency-key"), vec!["fresh-key"]);
    }

    #[test]
    fn context_user_rejected_replacement_clears_prior_actor() {
        fn ctx() -> Context {
            Context::new("co2", "asg2", 11, 5, None, Some("ops".to_owned())).expect("context")
        }
        fn build() -> HttpPmsPort<Rec> {
            HttpPmsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                stale_headers(),
                Rec::default(),
            )
            .with_context(ctx())
            .with_context_user("u-1")
        }
        let anonymous = HttpPmsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale_headers(),
            Rec::default(),
        )
        .with_context(ctx());
        for rejected in ["", "bad\nuser", "bad\u{7f}user", "éser"] {
            let cleared = build().with_context_user(rejected);
            let sent = cleared.send_headers();
            assert!(
                values(&sent, "x-erpx-context-user").is_empty(),
                "{rejected:?}"
            );
            assert_eq!(values(&sent, "authorization"), vec!["Bearer test"]);
            assert_eq!(cleared.scope_stamp(), anonymous.scope_stamp());
            assert_ne!(cleared.scope_stamp(), build().scope_stamp());
        }
        let overlong = build().with_context_user("x".repeat(257));
        assert!(values(&overlong.send_headers(), "x-erpx-context-user").is_empty());
        assert_eq!(overlong.scope_stamp(), anonymous.scope_stamp());
        let max_ok = "x".repeat(256);
        let maxed = build().with_context_user(max_ok.clone());
        assert_eq!(
            values(&maxed.send_headers(), "x-erpx-context-user"),
            vec![max_ok.as_str()]
        );
        let preserved = build().with_context(
            Context::new("co3", "asg2", 11, 5, None, Some("ops".to_owned())).expect("context"),
        );
        let sent = preserved.send_headers();
        assert_eq!(values(&sent, "x-erpx-context-user"), vec!["u-1"]);
        assert_eq!(values(&sent, "x-erpx-context-company"), vec!["co3"]);
        let replaced = build().with_context_user("u-2");
        assert_eq!(
            values(&replaced.send_headers(), "x-erpx-context-user"),
            vec!["u-2"]
        );
    }

    #[test]
    fn scope_stamp_tracks_actor_company_assignment_branch_and_slug() {
        fn ctx(
            company: &str,
            assignment: &str,
            revision: u64,
            version: u64,
            branch: Option<String>,
        ) -> Context {
            Context::new(company, assignment, revision, version, branch, None).expect("context")
        }

        fn build(slug: &str, context: Context, user: Option<&str>) -> HttpPmsPort<Rec> {
            let port = HttpPmsPort::new("http://127.0.0.1:4100", slug, Vec::new(), Rec::default())
                .with_context(context);
            match user {
                Some(user) => port.with_context_user(user),
                None => port,
            }
        }

        let plain = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Rec::default());
        assert_eq!(plain.scope_stamp(), "8:4:acme;||0|");
        let plain_selected = |selector: &str| {
            HttpPmsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![("x-erpx-requested-company".to_owned(), selector.to_owned())],
                Rec::default(),
            )
        };
        for selector in ["co-acme", "co-beacon", "", "a|1:b;", "a;1:b"] {
            let selected = plain_selected(selector);
            assert!(
                selected
                    .send_headers()
                    .iter()
                    .all(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-requested-company")),
                "{selector}"
            );
            assert_eq!(selected.scope_stamp(), plain.scope_stamp(), "{selector}");
        }
        let multi_selected = HttpPmsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-requested-company".to_owned(), "a".to_owned()),
                ("x-erpx-requested-company".to_owned(), "b".to_owned()),
            ],
            Rec::default(),
        );
        assert_eq!(multi_selected.scope_stamp(), plain.scope_stamp());
        let slug_mimic = HttpPmsPort::new(
            "http://127.0.0.1:4100",
            "x|1|1:a;",
            Vec::new(),
            Rec::default(),
        );
        let selector_a = HttpPmsPort::new(
            "http://127.0.0.1:4100",
            "x",
            vec![("x-erpx-requested-company".to_owned(), "a".to_owned())],
            Rec::default(),
        );
        assert_ne!(slug_mimic.scope_stamp(), selector_a.scope_stamp());
        let plain_x =
            HttpPmsPort::new("http://127.0.0.1:4100", "x", Vec::new(), Rec::default());
        assert_eq!(selector_a.scope_stamp(), plain_x.scope_stamp());
        let base = build("acme", ctx("co1", "asg1", 3, 1, None), Some("u-1"));
        let stamp = base.scope_stamp();
        assert!(stamp.ends_with("|0|"));
        let with_raw_selector = HttpPmsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "co-other".to_owned())],
            Rec::default(),
        )
        .with_context(ctx("co1", "asg1", 3, 1, None))
        .with_context_user("u-1");
        assert_eq!(stamp, with_raw_selector.scope_stamp());
        assert_eq!(
            stamp,
            build("acme", ctx("co1", "asg1", 3, 1, None), Some("u-1")).scope_stamp()
        );
        assert_ne!(
            stamp,
            build("northstar", ctx("co1", "asg1", 3, 1, None), Some("u-1")).scope_stamp()
        );
        assert_ne!(
            stamp,
            build("acme", ctx("co2", "asg1", 3, 1, None), Some("u-1")).scope_stamp()
        );
        assert_ne!(
            stamp,
            build("acme", ctx("co1", "asg2", 3, 1, None), Some("u-1")).scope_stamp()
        );
        assert_ne!(
            stamp,
            build("acme", ctx("co1", "asg1", 4, 1, None), Some("u-1")).scope_stamp()
        );
        assert_ne!(
            stamp,
            build("acme", ctx("co1", "asg1", 3, 2, None), Some("u-1")).scope_stamp()
        );
        assert_ne!(
            stamp,
            build(
                "acme",
                ctx("co1", "asg1", 3, 1, Some("br1".to_owned())),
                Some("u-1")
            )
            .scope_stamp()
        );
        assert_ne!(
            stamp,
            build("acme", ctx("co1", "asg1", 3, 1, None), Some("u-2")).scope_stamp()
        );
        assert_ne!(
            stamp,
            build("acme", ctx("co1", "asg1", 3, 1, None), None).scope_stamp()
        );
        assert_ne!(
            stamp,
            build(
                "acme",
                ctx("co1", "asg1", 3, 1, None).with_module("ops"),
                Some("u-1")
            )
            .scope_stamp()
        );
    }

    #[test]
    fn scope_stamp_tracks_work_company_branch_department_role_and_validity() {
        fn work(
            valid: bool,
            company: Option<&str>,
            branch: Option<&str>,
            department: Option<&str>,
            role: Option<&str>,
        ) -> WorkContext {
            WorkContext::new(
                valid,
                Vec::new(),
                Vec::new(),
                role.map(str::to_owned),
                branch.map(str::to_owned),
                department.map(str::to_owned),
                None,
            )
            .with_company(None, company.map(str::to_owned), None)
        }

        fn build(work: Option<WorkContext>) -> HttpPmsPort<Rec> {
            let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Rec::default())
                .with_context(Context::new("co1", "asg1", 3, 1, None, None).expect("context"))
                .with_context_user("u-1");
            match work {
                Some(work) => port.with_work_context(work),
                None => port,
            }
        }

        let base = build(Some(work(true, Some("north"), None, None, None)));
        assert_eq!(
            base.scope_stamp(),
            build(Some(work(true, Some("north"), None, None, None))).scope_stamp()
        );
        assert_ne!(base.scope_stamp(), build(None).scope_stamp());
        assert_ne!(
            base.scope_stamp(),
            build(Some(work(true, Some("south"), None, None, None))).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(Some(work(true, Some("north"), Some("bkk"), None, None))).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(Some(work(true, Some("north"), None, Some("ops"), None))).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(Some(work(true, Some("north"), None, None, Some("cashier")))).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(Some(work(false, Some("north"), None, None, None))).scope_stamp()
        );
        assert_ne!(
            build(Some(work(true, Some("ab"), Some("c"), None, None))).scope_stamp(),
            build(Some(work(true, Some("a"), Some("bc"), None, None))).scope_stamp()
        );
    }

    #[test]
    fn document_reply_pinned_to_requested_id() {
        let body = r##"{"document":{"id":"doc1","property_id":"prop1","guest_account_id":"ga1","kind":"receipt","finance_id":"finance-1","snapshot_json":"{\"total\":1500}","created_at":1767225600000}}"##;
        let doc = document_of(body, "doc1").expect("document").expect("some");
        assert_eq!(doc.id, "doc1");
        let foreign = body.replace("\"doc1\"", "\"doc-other\"");
        assert!(matches!(
            document_of(&foreign, "doc1"),
            Err(PmsError::Unavailable(_))
        ));
        assert_eq!(
            document_of(r#"{"document":null}"#, "doc1").expect("absent"),
            None
        );
        let negative = body.replace("\"created_at\":1767225600000", "\"created_at\":-1");
        assert!(matches!(
            document_of(&negative, "doc1"),
            Err(PmsError::Unavailable(_))
        ));
    }

    #[test]
    fn documents_reply_pinned_to_property_and_permission() {
        let body = r##"{"data":{"snapshot":{"property":{"id":"prop1","version":1},"records":[]},"permissions":["pms.cashier"],"documents":[{"id":"doc1","guest_account_id":"ga1","kind":"receipt","created_at":1767225600000},{"id":"doc2","guest_account_id":"ga2","kind":"invoice","created_at":1767225600001}]},"context":{}}"##;
        let docs = documents_of(body, "prop1").expect("documents");
        assert_eq!(docs.len(), 2);
        assert_eq!(docs[0].id, "doc1");
        assert_eq!(docs[0].property_id, "prop1");
        assert_eq!(docs[0].guest_account_id, "ga1");
        assert_eq!(docs[1].kind, "invoice");
        assert!(matches!(
            documents_of(body, "prop-other"),
            Err(PmsError::Unavailable(_))
        ));
        let denied = body.replace("\"pms.cashier\"", "\"pms.frontdesk\"");
        assert_eq!(
            documents_of(&denied, "prop1"),
            Err(PmsError::Forbidden)
        );
        let foreign = body.replace("\"doc1\"", "\"bad id!\"");
        assert!(matches!(
            documents_of(&foreign, "prop1"),
            Err(PmsError::Unavailable(_))
        ));
        let duplicate = body.replace("\"doc2\"", "\"doc1\"");
        assert!(matches!(
            documents_of(&duplicate, "prop1"),
            Err(PmsError::Unavailable(_))
        ));
    }

    #[test]
    fn documents_reply_rejects_malformed_records_and_stale_context() {
        let body = r##"{"data":{"snapshot":{"property":{"id":"prop1","version":1},"records":[]},"permissions":["pms.cashier"],"documents":[{"id":"doc1","guest_account_id":"ga1","kind":"receipt","created_at":1767225600000},{"id":"doc2","guest_account_id":"ga2","kind":"invoice","created_at":1767225600001}]},"context":{}}"##;
        let row = r#"{"id":"doc1","guest_account_id":"ga1","kind":"receipt","created_at":1767225600000}"#;
        let docs = r#""documents":[{"id":"doc1","guest_account_id":"ga1","kind":"receipt","created_at":1767225600000},{"id":"doc2","guest_account_id":"ga2","kind":"invoice","created_at":1767225600001}]"#;
        let rejected = |variant: String| {
            assert!(matches!(
                documents_of(&variant, "prop1"),
                Err(PmsError::Unavailable(_))
            ));
        };
        rejected(body.replace(row, "42"));
        rejected(body.replace(
            row,
            r#"{"id":"doc1","kind":"receipt","created_at":1767225600000}"#,
        ));
        rejected(body.replace(r#""ga1""#, r#""bad ga!""#));
        rejected(body.replace(r#""receipt""#, r#"" ""#));
        rejected(body.replace(r#""kind":"receipt""#, r#""kind":7"#));
        rejected(body.replace(",\"created_at\":1767225600000", ""));
        rejected(
            body.replace(
                "\"created_at\":1767225600000",
                "\"created_at\":\"1767225600000\"",
            ),
        );
        rejected(
            body.replace(
                "\"created_at\":1767225600000",
                "\"created_at\":1767225600000.5",
            ),
        );
        rejected(body.replace("\"created_at\":1767225600000", "\"created_at\":-1"));
        rejected(body.replace(docs, "\"documents\":{}"));
        rejected(
            body.replace(
                "\"snapshot\":{\"property\":{\"id\":\"prop1\",\"version\":1},\"records\":[]},",
                "",
            ),
        );
        rejected(body.replace(
            "\"snapshot\":{\"property\":{\"id\":\"prop1\",\"version\":1},\"records\":[]}",
            "\"snapshot\":null",
        ));
        rejected(body.replace("\"property\":{\"id\":\"prop1\",\"version\":1}", "\"property\":null"));
        rejected(body.replace("\"version\":1", "\"version\":0"));
        rejected(body.replace(",\"version\":1", ""));
        rejected(body.replace("\"version\":1", "\"version\":\"1\""));
        let rows = |count: usize| {
            (0..count)
                .map(|index| {
                    format!(
                        r#"{{"id":"doc{index}","guest_account_id":"ga1","kind":"receipt","created_at":1767225600000}}"#
                    )
                })
                .collect::<Vec<_>>()
                .join(",")
        };
        let page = |count: usize| {
            format!(
                r##"{{"data":{{"snapshot":{{"property":{{"id":"prop1","version":1}},"records":[]}},"permissions":["pms.cashier"],"documents":[{}]}},"context":{{}}}}"##,
                rows(count)
            )
        };
        rejected(page(201));
        assert_eq!(documents_of(&page(200), "prop1").expect("200 rows").len(), 200);
        assert_eq!(
            documents_of(&body.replace(docs, "\"documents\":[]"), "prop1").expect("empty"),
            Vec::new()
        );
        assert_eq!(
            documents_of(&body.replace(&format!(",{docs}"), ""), "prop1").expect("absent"),
            Vec::new()
        );
        assert_eq!(
            documents_of(&body.replace(docs, "\"documents\":null"), "prop1").expect("null"),
            Vec::new()
        );
        let reports = body.replace("\"pms.cashier\"", "\"pms.reports\"");
        assert_eq!(documents_of(&reports, "prop1").expect("reports").len(), 2);
    }

    use std::future::Future;
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone)]
    struct Script {
        gets: Arc<Mutex<usize>>,
        posts: Arc<Mutex<Vec<(Vec<(String, String)>, String)>>>,
        property_version: Arc<Mutex<i64>>,
        stay_version: Arc<Mutex<i64>>,
        night_version: Arc<Mutex<i64>>,
        good_stay_receipt: bool,
    }

    impl Script {
        fn new() -> Self {
            Self {
                gets: Arc::new(Mutex::new(0)),
                posts: Arc::new(Mutex::new(Vec::new())),
                property_version: Arc::new(Mutex::new(3)),
                stay_version: Arc::new(Mutex::new(2)),
                night_version: Arc::new(Mutex::new(2)),
                good_stay_receipt: false,
            }
        }

        fn bump(&self) {
            *self.property_version.lock().expect("versions lock") += 1;
            *self.stay_version.lock().expect("versions lock") += 1;
            *self.night_version.lock().expect("versions lock") += 1;
        }
    }

    impl Transport for Script {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            *self.gets.lock().expect("gets lock") += 1;
            let body = format!(
                r##"{{"data":{{"snapshot":{{"property":{{"id":"prop1","version":{}}},"records":[{{"kind":"stay","id":"stay1","version":{}}},{{"kind":"night","id":"night1","version":{}}}]}}}}}}"##,
                self.property_version.lock().expect("versions lock"),
                self.stay_version.lock().expect("versions lock"),
                self.night_version.lock().expect("versions lock")
            );
            Ok(TransportResponse { status: 200, body })
        }

        fn post(
            &self,
            _url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            let mut posts = self.posts.lock().expect("posts lock");
            posts.push((headers.to_vec(), body.to_owned()));
            if posts.len() == 1 {
                drop(posts);
                self.bump();
                return Err("response lost".to_owned());
            }
            Ok(TransportResponse {
                status: 200,
                body: if self.good_stay_receipt && body.contains("\"operation\":\"stay.") {
                    let expected = serde_json::from_str::<Value>(body)
                        .ok()
                        .and_then(|value| {
                            value.get("expectedVersion").and_then(Value::as_i64)
                        })
                        .unwrap_or_default();
                    format!(
                        r#"{{"data":{{"id":"stay1","propertyId":"prop1","version":{}}}}}"#,
                        expected + 1
                    )
                } else {
                    r#"{"data":{"ok":true}}"#.to_owned()
                },
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    fn script_port(script: Script) -> HttpPmsPort<Script> {
        HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), script)
    }

    #[test]
    fn stay_retry_replays_pinned_body_after_lost_response() {
        let mut script = Script::new();
        script.good_stay_receipt = true;
        let port = script_port(script.clone());
        let intent = StayIntent {
            stay_id: "stay1".to_owned(),
            action: StayAction::CheckIn,
            key: "stay-key-0001".to_owned(),
        };
        let first = run(port.stay_action(&intent));
        assert!(matches!(first, Err(PmsError::Unavailable(_))));
        let retry = run(port.stay_action(&intent)).expect("retry");
        assert_eq!(retry.get("id"), Some(&Value::String("stay1".to_owned())));
        assert_eq!(retry.get("version"), Some(&Value::from(4)));
        let posts = script.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].1, posts[1].1);
        assert!(posts[0].1.contains("\"expectedStayVersion\":2"));
        assert_eq!(
            values(&posts[0].0, "idempotency-key"),
            vec!["stay-key-0001"]
        );
        assert_eq!(values(&posts[1].0, "idempotency-key"), vec!["stay-key-0001"]);
        drop(posts);
        assert_eq!(*script.gets.lock().expect("gets lock"), 1);
        let again = run(port.stay_action(&intent)).expect("fresh attempt");
        assert_eq!(again.get("id"), Some(&Value::String("stay1".to_owned())));
        assert_eq!(again.get("version"), Some(&Value::from(5)));
        let posts = script.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 3);
        assert!(posts[2].1.contains("\"expectedStayVersion\":3"));
        drop(posts);
        assert_eq!(*script.gets.lock().expect("gets lock"), 2);
    }

    #[test]
    fn pinned_key_rejects_different_payload_without_sending() {
        let mut script = Script::new();
        script.good_stay_receipt = true;
        let port = script_port(script.clone());
        let intent = StayIntent {
            stay_id: "stay1".to_owned(),
            action: StayAction::CheckIn,
            key: "stay-key-0002".to_owned(),
        };
        let first = run(port.stay_action(&intent));
        assert!(matches!(first, Err(PmsError::Unavailable(_))));
        let changed = StayIntent {
            stay_id: "stay1".to_owned(),
            action: StayAction::CheckOut {
                late_fee_minor: 100,
                reason: "late".to_owned(),
            },
            key: "stay-key-0002".to_owned(),
        };
        let blocked = run(port.stay_action(&changed));
        assert!(matches!(blocked, Err(PmsError::Conflict(_))));
        assert_eq!(script.posts.lock().expect("posts lock").len(), 1);
        assert_eq!(*script.gets.lock().expect("gets lock"), 1);
        let retry = run(port.stay_action(&intent)).expect("retry");
        assert_eq!(retry.get("id"), Some(&Value::String("stay1".to_owned())));
        assert_eq!(retry.get("version"), Some(&Value::from(4)));
        let posts = script.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].1, posts[1].1);
    }

    #[test]
    fn checkout_and_charge_receipts_reject_wrong_partial_and_missing_data() {
        let good_stay = serde_json::json!({"id":"stay1","propertyId":"prop1","version":4});
        assert!(stay_receipt(&good_stay, "prop1", 3, "stay1").is_ok());
        for bad in [
            serde_json::json!({"id":"stay2","propertyId":"prop1","version":4}),
            serde_json::json!({"id":"stay1","propertyId":"prop2","version":4}),
            serde_json::json!({"id":"stay1","propertyId":"prop1","version":3}),
            serde_json::json!({"id":"stay1","propertyId":"prop1"}),
            serde_json::json!({"id":"stay1"}),
            serde_json::json!({"ok":true}),
            serde_json::json!({}),
        ] {
            assert!(
                matches!(stay_receipt(&bad, "prop1", 3, "stay1"), Err(PmsError::Unavailable(_))),
                "{bad}"
            );
        }
        let good_charge = serde_json::json!({"id":"pms-entry-1","accountId":"ga1","propertyId":"prop1","version":4,"state":"open","due":25050,"advance":0,"deposit":0});
        assert!(charge_receipt(&good_charge, "prop1", 3, "ga1").is_ok());
        for key in ["state", "due", "advance", "deposit"] {
            let mut partial = good_charge.clone();
            partial.as_object_mut().expect("object").remove(key);
            assert!(
                matches!(charge_receipt(&partial, "prop1", 3, "ga1"), Err(PmsError::Unavailable(_))),
                "missing {key}"
            );
        }
    }

    #[test]
    fn transfer_and_correction_review_receipts_match_owner_property_versions() {
        let requested = serde_json::json!({"id":"tr1","propertyId":"prop1","version":3,"state":"pending","transferVersion":1});
        assert!(transfer_receipt(&requested, "prop1", 3, None, "pending", 1, None).is_ok());
        let bumped_request = serde_json::json!({"id":"tr1","propertyId":"prop1","version":4,"state":"pending","transferVersion":1});
        assert!(matches!(
            transfer_receipt(&bumped_request, "prop1", 3, None, "pending", 1, None),
            Err(PmsError::Unavailable(_))
        ));
        let cancelled = serde_json::json!({"id":"tr1","propertyId":"prop1","version":3,"state":"cancelled","transferVersion":2});
        assert!(transfer_receipt(&cancelled, "prop1", 3, Some("tr1"), "cancelled", 2, None).is_ok());
        for bad in [
            serde_json::json!({"id":"tr2","propertyId":"prop1","version":3,"state":"cancelled","transferVersion":2}),
            serde_json::json!({"id":"tr1","propertyId":"prop2","version":3,"state":"cancelled","transferVersion":2}),
            serde_json::json!({"id":"tr1","propertyId":"prop1","version":4,"state":"cancelled","transferVersion":2}),
            serde_json::json!({"id":"tr1","propertyId":"prop1","version":3,"state":"pending","transferVersion":2}),
            serde_json::json!({"id":"tr1","propertyId":"prop1","version":3,"state":"cancelled","transferVersion":1}),
            serde_json::json!({"id":"tr1","propertyId":"prop1","version":3,"state":"cancelled"}),
            serde_json::json!({"ok":true}),
        ] {
            assert!(
                matches!(
                    transfer_receipt(&bad, "prop1", 3, Some("tr1"), "cancelled", 2, None),
                    Err(PmsError::Unavailable(_))
                ),
                "{bad}"
            );
        }
        let verified = serde_json::json!({"id":"tr1","propertyId":"prop1","version":4,"state":"verified","transferVersion":2,"entryId":"e1","bankTransactionId":"bank1"});
        assert!(transfer_receipt(&verified, "prop1", 4, Some("tr1"), "verified", 2, Some("bank1")).is_ok());
        for bad in [
            serde_json::json!({"id":"tr1","propertyId":"prop1","version":3,"state":"verified","transferVersion":2,"entryId":"e1","bankTransactionId":"bank1"}),
            serde_json::json!({"id":"tr1","propertyId":"prop1","version":4,"state":"verified","transferVersion":2,"entryId":"e1","bankTransactionId":"bank2"}),
            serde_json::json!({"id":"tr1","propertyId":"prop1","version":4,"state":"verified","transferVersion":2,"bankTransactionId":"bank1"}),
            serde_json::json!({"id":"tr1","propertyId":"prop1","version":4,"state":"verified","transferVersion":2,"entryId":"e1"}),
        ] {
            assert!(
                matches!(
                    transfer_receipt(&bad, "prop1", 4, Some("tr1"), "verified", 2, Some("bank1")),
                    Err(PmsError::Unavailable(_))
                ),
                "{bad}"
            );
        }
        let approved = serde_json::json!({"id":"c1","propertyId":"prop1","version":4,"status":"approved","correctionVersion":2,"reversalEntryId":"e9"});
        assert!(correction_review_receipt(&approved, "prop1", 3, "c1", 1, true).is_ok());
        let rejected = serde_json::json!({"id":"c1","propertyId":"prop1","version":4,"status":"rejected","correctionVersion":2,"reversalEntryId":null});
        assert!(correction_review_receipt(&rejected, "prop1", 3, "c1", 1, false).is_ok());
        for bad in [
            serde_json::json!({"id":"c1","propertyId":"prop1","version":3,"status":"approved","correctionVersion":2,"reversalEntryId":"e9"}),
            serde_json::json!({"id":"c2","propertyId":"prop1","version":4,"status":"approved","correctionVersion":2,"reversalEntryId":"e9"}),
            serde_json::json!({"id":"c1","propertyId":"prop1","version":4,"status":"rejected","correctionVersion":2,"reversalEntryId":"e9"}),
            serde_json::json!({"id":"c1","propertyId":"prop1","version":4,"status":"approved","correctionVersion":2,"reversalEntryId":null}),
            serde_json::json!({"id":"c1","propertyId":"prop1","status":"approved","correctionVersion":2,"reversalEntryId":"e9"}),
        ] {
            assert!(
                matches!(
                    correction_review_receipt(&bad, "prop1", 3, "c1", 1, true),
                    Err(PmsError::Unavailable(_))
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn checkout_ack_bad_receipt_settles_without_resending() {
        let script = Script::new();
        let port = script_port(script.clone());
        let intent = StayIntent {
            stay_id: "stay1".to_owned(),
            action: StayAction::CheckOut {
                late_fee_minor: 0,
                reason: String::new(),
            },
            key: "checkout-key-01".to_owned(),
        };
        let first = run(port.stay_action(&intent));
        assert!(matches!(first, Err(PmsError::Unavailable(_))));
        let retry = run(port.stay_action(&intent));
        assert!(matches!(retry, Err(PmsError::Conflict(_))));
        let posts = script.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].1, posts[1].1);
        assert!(posts[0].1.contains("\"operation\":\"stay.check_out\""));
        drop(posts);
        let again = run(port.stay_action(&intent));
        assert!(matches!(again, Err(PmsError::Conflict(_))));
        assert_eq!(script.posts.lock().expect("posts lock").len(), 2);
        assert_eq!(*script.gets.lock().expect("gets lock"), 1);
    }

    #[test]
    fn checkin_ack_bad_receipt_settles_without_resending() {
        let script = Script::new();
        let port = script_port(script.clone());
        let intent = StayIntent {
            stay_id: "stay1".to_owned(),
            action: StayAction::CheckIn,
            key: "checkin-key-01".to_owned(),
        };
        let first = run(port.stay_action(&intent));
        assert!(matches!(first, Err(PmsError::Unavailable(_))));
        let retry = run(port.stay_action(&intent));
        assert!(matches!(retry, Err(PmsError::Conflict(_))));
        let posts = script.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].1, posts[1].1);
        assert!(posts[0].1.contains("\"operation\":\"stay.check_in\""));
        drop(posts);
        let again = run(port.stay_action(&intent));
        assert!(matches!(again, Err(PmsError::Conflict(_))));
        assert_eq!(script.posts.lock().expect("posts lock").len(), 2);
        assert_eq!(*script.gets.lock().expect("gets lock"), 1);
    }

    #[test]
    fn reservation_receipts_reject_wrong_partial_and_missing_data() {
        let created = serde_json::json!({"id":"res9","propertyId":"prop1","version":4});
        assert!(reservation_receipt(&created, "prop1", 3, None).is_ok());
        assert!(reservation_receipt(&created, "prop1", 3, Some("res9")).is_ok());
        for bad in [
            serde_json::json!({"id":"res8","propertyId":"prop1","version":4}),
            serde_json::json!({"id":"res9","propertyId":"prop2","version":4}),
            serde_json::json!({"id":"res9","propertyId":"prop1","version":3}),
            serde_json::json!({"id":"res9","propertyId":"prop1","version":5}),
            serde_json::json!({"id":"res9","propertyId":"prop1"}),
            serde_json::json!({"id":"res9","version":4}),
            serde_json::json!({"propertyId":"prop1","version":4}),
            serde_json::json!({"ok":true}),
            serde_json::json!({}),
        ] {
            assert!(
                matches!(
                    reservation_receipt(&bad, "prop1", 3, Some("res9")),
                    Err(PmsError::Unavailable(_))
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn night_resume_key_reuse_blocked_and_retry_replays_pinned_body() {
        let script = Script::new();
        let port = script_port(script.clone());
        let intent = SectionIntent {
            target_id: "night1".to_owned(),
            action: SectionAction::NightResume {
                night_id: "night1".to_owned(),
            },
            key: "night-key-0001".to_owned(),
        };
        let first = run(port.section_action(&intent));
        assert!(matches!(first, Err(PmsError::Unavailable(_))));
        let changed = SectionIntent {
            target_id: "night1".to_owned(),
            action: SectionAction::NightResume {
                night_id: "night2".to_owned(),
            },
            key: "night-key-0001".to_owned(),
        };
        let blocked = run(port.section_action(&changed));
        assert!(matches!(blocked, Err(PmsError::Conflict(_))));
        assert_eq!(script.posts.lock().expect("posts lock").len(), 1);
        let retry = run(port.section_action(&intent));
        assert!(retry.is_err());
        let posts = script.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].1, posts[1].1);
        drop(posts);
        assert_eq!(*script.gets.lock().expect("gets lock"), 1);
    }

    #[test]
    fn scoped_front_access_fails_closed_without_authorized_choice() {
        use crate::screens::{FrontAccess, FrontCompanyChoice};
        let north = FrontCompanyChoice {
            id: "company:acme:north".to_owned(),
            label: "North".to_owned(),
            holding: "acme".to_owned(),
            slug: "north".to_owned(),
        };
        assert_eq!(
            scoped_front_access(&[north.clone()], &[], None, &[], false),
            FrontAccess::Denied
        );
        assert_eq!(
            scoped_front_access(
                &[north.clone()],
                &["company:acme:other".to_owned()],
                Some("/acme/north/branches/main/"),
                &["branches/main"],
                false
            ),
            FrontAccess::Denied
        );
        let blank = FrontCompanyChoice {
            label: String::new(),
            ..north
        };
        assert_eq!(
            scoped_front_access(
                &[blank],
                &["company:acme:north".to_owned()],
                None,
                &[],
                false
            ),
            FrontAccess::Denied
        );
    }

    #[test]
    fn scoped_front_access_redirects_remembered_authorized_location() {
        use crate::screens::{FrontAccess, FrontCompanyChoice};
        let north = FrontCompanyChoice {
            id: "company:acme:north".to_owned(),
            label: "North".to_owned(),
            holding: "acme".to_owned(),
            slug: "north".to_owned(),
        };
        let south = FrontCompanyChoice {
            id: "company:acme:south".to_owned(),
            label: "South".to_owned(),
            holding: "acme".to_owned(),
            slug: "south".to_owned(),
        };
        assert_eq!(
            scoped_front_access(
                &[north, south],
                &["company:acme:north".to_owned()],
                Some("/acme/north/branches/main/"),
                &["branches/main"],
                false
            ),
            FrontAccess::Redirect("/acme/north/branches/main/".to_owned())
        );
    }

    #[test]
    fn scoped_front_access_picker_when_remembered_outside_scope_and_denied_without_location() {
        use crate::screens::{FrontAccess, FrontCompanyChoice};
        let north = FrontCompanyChoice {
            id: "company:acme:north".to_owned(),
            label: "North".to_owned(),
            holding: "acme".to_owned(),
            slug: "north".to_owned(),
        };
        let south = FrontCompanyChoice {
            id: "company:acme:south".to_owned(),
            label: "South".to_owned(),
            holding: "acme".to_owned(),
            slug: "south".to_owned(),
        };
        let allowed_north = ["company:acme:north".to_owned()];
        assert_eq!(
            scoped_front_access(
                &[north.clone(), south.clone()],
                &allowed_north,
                Some("/acme/south/branches/main/"),
                &["branches/main"],
                false
            ),
            FrontAccess::Picker(vec![north.clone()])
        );
        assert_eq!(
            scoped_front_access(
                &[north.clone()],
                &allowed_north,
                Some("/acme/north/branches/other/"),
                &["branches/main"],
                false
            ),
            FrontAccess::Picker(vec![north.clone()])
        );
        assert_eq!(
            scoped_front_access(
                &[north.clone()],
                &allowed_north,
                Some("/acme/north/branches/main/"),
                &[],
                false
            ),
            FrontAccess::Denied
        );
        assert_eq!(
            scoped_front_access(
                &[north.clone()],
                &allowed_north,
                None,
                &["  "],
                false
            ),
            FrontAccess::Denied
        );
        assert_eq!(
            scoped_front_access(
                &[north.clone()],
                &allowed_north,
                None,
                &[],
                true
            ),
            FrontAccess::Denied
        );
        assert_eq!(
            scoped_front_access(
                &[north.clone(), south.clone()],
                &allowed_north,
                Some("/acme/south/branches/main/"),
                &["branches/main"],
                true
            ),
            FrontAccess::Picker(vec![north.clone()])
        );
        let allowed_both = [
            "company:acme:north".to_owned(),
            "company:acme:south".to_owned(),
        ];
        assert_eq!(
            scoped_front_access(
                &[north.clone(), south.clone()],
                &allowed_both,
                Some("/acme/south/branches/main/"),
                &["branches/main"],
                false
            ),
            FrontAccess::Redirect("/acme/south/branches/main/".to_owned())
        );
        assert_eq!(
            scoped_front_access(
                &[north, south],
                &allowed_both,
                Some("/acme/east/branches/main/"),
                &["branches/main"],
                false
            ),
            FrontAccess::Picker(vec![
                FrontCompanyChoice {
                    id: "company:acme:north".to_owned(),
                    label: "North".to_owned(),
                    holding: "acme".to_owned(),
                    slug: "north".to_owned(),
                },
                FrontCompanyChoice {
                    id: "company:acme:south".to_owned(),
                    label: "South".to_owned(),
                    holding: "acme".to_owned(),
                    slug: "south".to_owned(),
                },
            ])
        );
    }

    #[test]
    fn session_front_choice_reads_only_the_authenticated_workspace() {
        let work = WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            None,
            Some("main".to_owned()),
            None,
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            Some("North".to_owned()),
        );
        let got = session_front_choice(Some(&work), "acme").expect("session choice");
        assert_eq!(got.choice.id, "company:acme:north");
        assert_eq!(got.choice.label, "North");
        assert_eq!(got.choice.holding, "acme");
        assert_eq!(got.choice.slug, "north");
        assert_eq!(got.location, "branches/main");
        assert_eq!(session_front_choice(None, "acme"), None);
        assert_eq!(session_front_choice(Some(&work), ""), None);
        assert_eq!(session_front_choice(Some(&work), "Bad Slug"), None);
        let invalid = WorkContext::new(
            false,
            Vec::new(),
            Vec::new(),
            None,
            Some("main".to_owned()),
            None,
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            None,
        );
        assert_eq!(session_front_choice(Some(&invalid), "acme"), None);
        let expired = WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            Some("main".to_owned()),
            None,
            Some(1),
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            None,
        );
        assert_eq!(session_front_choice(Some(&expired), "acme"), None);
        let no_branch = WorkContext::new(true, Vec::new(), Vec::new(), None, None, None, None)
            .with_company(
                Some("company:acme:north".to_owned()),
                Some("north".to_owned()),
                None,
            );
        assert_eq!(session_front_choice(Some(&no_branch), "acme"), None);
        let bad_slug = WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            Some("main".to_owned()),
            None,
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("North HQ".to_owned()),
            None,
        );
        assert_eq!(session_front_choice(Some(&bad_slug), "acme"), None);
        let bad_branch = WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            Some("Main Branch".to_owned()),
            None,
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            None,
        );
        assert_eq!(session_front_choice(Some(&bad_branch), "acme"), None);
        let blank_id = WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            Some("main".to_owned()),
            None,
            None,
        )
        .with_company(Some("  ".to_owned()), Some("north".to_owned()), None);
        assert_eq!(session_front_choice(Some(&blank_id), "acme"), None);
        let no_name = WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            Some("main".to_owned()),
            None,
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            Some("  ".to_owned()),
        );
        assert_eq!(
            session_front_choice(Some(&no_name), "acme")
                .expect("label falls back")
                .choice
                .label,
            "north"
        );
        let department = WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            Some("main".to_owned()),
            Some("front".to_owned()),
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            None,
        );
        assert_eq!(
            session_front_choice(Some(&department), "acme")
                .expect("department choice")
                .location,
            "branches/main/departments/front"
        );
        let bad_department = WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            Some("main".to_owned()),
            Some("Front Desk".to_owned()),
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            None,
        );
        assert_eq!(session_front_choice(Some(&bad_department), "acme"), None);
        let department_no_branch = WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            None,
            Some("front".to_owned()),
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            None,
        );
        assert_eq!(
            session_front_choice(Some(&department_no_branch), "acme"),
            None
        );
    }

    #[test]
    fn page_param_bounds_legacy_page_range() {
        assert_eq!(page_param(None).expect("no cursor"), None);
        assert_eq!(page_param(Some("")).expect("empty cursor"), None);
        assert_eq!(
            page_param(Some("0")).expect("first page"),
            Some("0".to_owned())
        );
        assert_eq!(
            page_param(Some("10000")).expect("last page"),
            Some("10000".to_owned())
        );
        assert!(matches!(
            page_param(Some("10001")),
            Err(PmsError::Invalid(_))
        ));
        assert!(matches!(
            page_param(Some("-1")),
            Err(PmsError::Invalid(_))
        ));
        assert!(matches!(
            page_param(Some("1.5")),
            Err(PmsError::Invalid(_))
        ));
    }

    #[test]
    fn session_front_choice_denies_expired_lease() {
        let expired = WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            Some("main".to_owned()),
            None,
            Some(1),
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            None,
        );
        assert!(expired.lease_expired(erpx_client::now_ms()));
        assert_eq!(session_front_choice(Some(&expired), "acme"), None);
        if let Some(now) = erpx_client::now_ms() {
            let leased = WorkContext::new(
                true,
                Vec::new(),
                Vec::new(),
                None,
                Some("main".to_owned()),
                None,
                Some(now + 60_000),
            )
            .with_company(
                Some("company:acme:north".to_owned()),
                Some("north".to_owned()),
                None,
            );
            assert!(!leased.lease_expired(Some(now)));
            assert!(session_front_choice(Some(&leased), "acme").is_some());
        }
    }

    #[test]
    fn http_front_access_denies_without_session_workspace() {
        use crate::screens::FrontAccess;
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Rec::default());
        assert_eq!(
            run(port.front_access(Some("/acme/north/branches/main/"), false))
                .expect("front access"),
            FrontAccess::Denied
        );
        assert_eq!(
            run(port.front_access(None, false)).expect("front access"),
            FrontAccess::Denied
        );
    }

    #[test]
    fn http_front_access_redirects_only_the_session_choice() {
        use crate::screens::FrontAccess;
        let work = WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            Some("main".to_owned()),
            None,
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            Some("North".to_owned()),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Rec::default())
            .with_work_context(work);
        assert_eq!(
            run(port.front_access(None, false)).expect("front access"),
            FrontAccess::Redirect("/acme/north".to_owned())
        );
        assert_eq!(
            run(port.front_access(Some("/acme/north/branches/main/"), false))
                .expect("front access"),
            FrontAccess::Redirect("/acme/north/branches/main/".to_owned())
        );
        let choice = crate::screens::FrontCompanyChoice {
            id: "company:acme:north".to_owned(),
            label: "North".to_owned(),
            holding: "acme".to_owned(),
            slug: "north".to_owned(),
        };
        assert_eq!(
            run(port.front_access(Some("/acme/south/branches/main/"), false))
                .expect("front access"),
            FrontAccess::Picker(vec![choice.clone()])
        );
        assert_eq!(
            run(port.front_access(None, true)).expect("front access"),
            FrontAccess::Picker(vec![choice.clone()])
        );
        assert_eq!(
            run(port.front_access(Some("/acme/north/branches/main/"), true))
                .expect("front access"),
            FrontAccess::Picker(vec![choice])
        );
    }

    #[test]
    fn http_front_access_denies_session_without_branch() {
        use crate::screens::FrontAccess;
        let work = WorkContext::new(true, Vec::new(), Vec::new(), None, None, None, None)
            .with_company(
                Some("company:acme:north".to_owned()),
                Some("north".to_owned()),
                None,
            );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Rec::default())
            .with_work_context(work);
        assert_eq!(
            run(port.front_access(None, false)).expect("front access"),
            FrontAccess::Denied
        );
    }

    #[test]
    fn shift_operate_requires_open_owner_and_business_date() {
        let shift = Shift {
            id: "sh1".to_owned(),
            name: "Front till".to_owned(),
            user_id: "u1".to_owned(),
            date: "2026-01-01".to_owned(),
            state: "open".to_owned(),
            opening_minor: 0,
            cash_minor: 0,
            counted_minor: 0,
            variance_minor: 0,
            handover: String::new(),
            reviewed_by: String::new(),
        };
        assert!(can_shift_operate(&shift, "u1", "2026-01-01"));
        assert!(!can_shift_operate(&shift, "u2", "2026-01-01"));
        assert!(!can_shift_operate(&shift, "u1", "2026-01-02"));
        assert!(!can_shift_operate(&shift, "", "2026-01-01"));
        let closed = Shift { state: "closed".to_owned(), ..shift.clone() };
        assert!(!can_shift_operate(&closed, "u1", "2026-01-01"));
    }

    #[test]
    fn http_get_shift_rejects_malformed_id_without_transport() {
        let rec = Rec::default();
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let long = "x".repeat(129);
        for id in ["", "sh\u{1}1", long.as_str()] {
            assert!(
                matches!(run(port.get_shift(id)), Err(PmsError::Invalid(_))),
                "must be invalid: {id:?}"
            );
        }
        assert_eq!(rec.calls.lock().expect("calls lock").len(), 0);
    }

    #[derive(Clone)]
    struct PushRec {
        body: String,
        calls: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    }

    impl PushRec {
        fn new(body: &str) -> Self {
            Self {
                body: body.to_owned(),
                calls: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl Transport for PushRec {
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
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }
    }

    fn push_port(body: &str) -> HttpPmsPort<PushRec> {
        let context =
            Context::new("company-1", "assign-1", 1, 1, None, None).expect("context");
        HttpPmsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![(
                "x-erpx-context-session".to_owned(),
                "session-1".to_owned(),
            )],
            PushRec::new(body),
        )
        .with_context(context)
        .with_context_user("user-1")
    }

    #[derive(Clone, Default)]
    struct EntryRec {
        status: u16,
        body: String,
        urls: Arc<Mutex<Vec<String>>>,
    }

    impl EntryRec {
        fn reply(status: u16, body: &str) -> Self {
            Self {
                status,
                body: body.to_owned(),
                urls: Arc::new(Mutex::new(Vec::new())),
            }
        }
        fn urls(&self) -> Vec<String> {
            self.urls.lock().expect("urls lock").clone()
        }
    }

    impl Transport for EntryRec {
        fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.urls.lock().expect("urls lock").push(url.to_owned());
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }
    }

    fn entry_body(records: &str) -> String {
        format!(
            r#"{{"data":{{"snapshot":{{"property":{{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{{"currency":"THB"}}}},"records":[{records}]}},"defaultDate":"2026-01-01","permissions":["pms.cashier"],"userId":"u1"}},"context":{{}}}}"#
        )
    }

    fn entry_row(kind: &str, total: i64) -> String {
        format!(
            r#"{{"id":"e1","kind":"{kind}","version":1,"data":{{"guestAccountId":"ga1","date":"2026-01-01","description":"Minibar","kind":"charge","reference":"r1","net":900,"service":100,"tax":53,"total":{total},"method":"cash","originalId":""}}}}"#
        )
    }

    #[test]
    fn http_get_entry_pins_entry_and_maps_errors() {
        let rec = EntryRec::reply(200, &entry_body(&entry_row("entry", 1053)));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let entry = run(port.get_entry("e1")).expect("entry").expect("pinned entry");
        assert_eq!(entry.id, "e1");
        assert_eq!(entry.account_id, "ga1");
        assert_eq!(entry.total_minor, 1053);
        assert_eq!(entry.currency, "THB");
        assert_eq!(rec.urls().len(), 1);
        assert!(rec.urls()[0].contains("view=detail&id=e1"), "{}", rec.urls()[0]);

        let rec = EntryRec::reply(200, &entry_body(&entry_row("guest_account", 1053)));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_entry("e1")).expect("foreign kind"), None);

        let rec = EntryRec::reply(200, &entry_body(""));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(matches!(
            run(port.get_entry("e1")),
            Err(PmsError::Unavailable(_))
        ));

        let denied = entry_body(&entry_row("entry", 1053)).replace("pms.cashier", "pms.read");
        let rec = EntryRec::reply(200, &denied);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_entry("e1")).expect("denied entry"), None);

        let malformed = entry_body(&entry_row("entry", 1053))
            .replace("\"permissions\":[\"pms.cashier\"]", "\"permissions\":\"pms.cashier\"");
        let rec = EntryRec::reply(200, &malformed);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(matches!(
            run(port.get_entry("e1")),
            Err(PmsError::Unavailable(_))
        ));

        let rec = EntryRec::reply(200, &entry_body(&entry_row("entry", 1000)));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(matches!(
            run(port.get_entry("e1")),
            Err(PmsError::Unavailable(_))
        ));

        let rec = EntryRec::reply(
            404,
            r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_entry("e1")).expect("missing entry"), None);

        let rec = EntryRec::reply(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"no"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_entry("e1")), Err(PmsError::Forbidden));
    }

    #[test]
    fn cashier_record_target_maps_only_pms_overview_kinds() {
        assert_eq!(
            cashier_record_target("pms", "pms_record", "overview"),
            Ok(CashierRecordTarget::Stay)
        );
        assert_eq!(
            cashier_record_target("pms", "pms_entry", "overview"),
            Ok(CashierRecordTarget::Entry)
        );
        assert_eq!(
            cashier_record_target("pms", "pms_hotel_sources", "overview"),
            Ok(CashierRecordTarget::HotelSources)
        );
        assert_eq!(
            cashier_record_target("pms", "pms_hotel_record", "overview"),
            Ok(CashierRecordTarget::HotelRecord)
        );
        for (app, kind, section) in [
            ("pos", "pms_entry", "overview"),
            ("pms", "pms_room", "overview"),
            ("pms", "", "overview"),
            ("pms", " pms_entry", "overview"),
            ("pms", "PMS_ENTRY", "overview"),
            ("pms", "pms_entry", "history"),
            ("pms", "pms_entry", ""),
            ("pms", "pms_entry", "Overview"),
            ("pms", "pms_receipt", "overview"),
            ("pos", "pms_receipt", "overview"),
            ("pms", "pos_receipt", "overview"),
            ("pms", "pms_receipt", "history"),
            ("pms", "pms_receipt ", "overview"),
        ] {
            assert_eq!(
                cashier_record_target(app, kind, section),
                Err(PmsError::NotFound),
                "must be not found: {app:?} {kind:?} {section:?}"
            );
        }
        assert!(can_cashier_record(&["pms.cashier".to_owned()]));
        assert!(!can_cashier_record(&["pms.reports".to_owned()]));
        assert!(!can_cashier_record(&["pms.read".to_owned()]));
        assert!(!can_cashier_record(&[]));
    }

    #[test]
    fn http_get_cashier_record_pins_kinds_and_gates_cashier() {
        let rec = EntryRec::reply(200, &entry_body(&entry_row("entry", 1053)));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let record = run(port.get_cashier_record(
            "pms", "pms_entry", "overview", "e1", "", "", "", 0,
        ))
        .expect("cashier entry")
        .expect("pinned entry");
        match record {
            CashierRecord::Entry(entry) => {
                assert_eq!(entry.id, "e1");
                assert_eq!(entry.account_id, "ga1");
                assert_eq!(entry.total_minor, 1053);
                assert_eq!(entry.currency, "THB");
            }
            other => panic!("expected entry, got {other:?}"),
        }
        assert_eq!(rec.urls().len(), 1);
        assert!(rec.urls()[0].contains("view=detail&id=e1"), "{}", rec.urls()[0]);

        let reports_only = entry_body(&entry_row("entry", 1053)).replace("pms.cashier", "pms.reports");
        let rec = EntryRec::reply(200, &reports_only);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_cashier_record("pms", "pms_entry", "overview", "e1", "", "", "", 0))
                .expect("denied entry"),
            None
        );

        let rec = EntryRec::reply(200, &entry_body(&stay_row("stay")));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        let record = run(port.get_cashier_record(
            "pms", "pms_record", "overview", "s1", "", "", "", 0,
        ))
        .expect("cashier stay")
        .expect("pinned stay");
        match record {
            CashierRecord::Stay(stay) => {
                assert_eq!(stay.id, "s1");
                assert_eq!(stay.total_minor, 1000);
                assert_eq!(stay.currency, "THB");
            }
            other => panic!("expected stay, got {other:?}"),
        }

        let read_only = entry_body(&stay_row("stay")).replace("pms.cashier", "pms.read");
        let rec = EntryRec::reply(200, &read_only);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_cashier_record("pms", "pms_record", "overview", "s1", "", "", "", 0))
                .expect("denied stay"),
            None
        );

        let rec = EntryRec::reply(200, &entry_body(&entry_row("entry", 1053)));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        for (app, kind, section) in [
            ("pos", "pms_entry", "overview"),
            ("pms", "pms_room", "overview"),
            ("pms", "pms_entry", "history"),
            ("pms", "pms_entry", ""),
        ] {
            assert_eq!(
                run(port.get_cashier_record(app, kind, section, "e1", "", "", "", 0)),
                Err(PmsError::NotFound),
                "must be not found without fetch: {app:?} {kind:?} {section:?}"
            );
        }
        assert!(rec.urls().is_empty(), "rejected route must not reach transport");

        let rec = EntryRec::reply(
            200,
            &hotel_record_body("prop1", "e1", r#""description":"Minibar","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        assert!(matches!(
            run(port.get_cashier_record(
                "pms", "pms_hotel_record", "overview", "e1", "prop1", "", "", 0,
            )),
            Err(PmsError::Invalid(_))
        ));
        assert!(rec.urls().is_empty(), "hotel record without company must not reach transport");

        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        let record = run(port.get_cashier_record(
            "pms", "pms_hotel_record", "overview", "e1", "prop1", "", "", 0,
        ))
        .expect("cashier hotel record")
        .expect("pinned hotel record");
        match record {
            CashierRecord::HotelRecord(row) => {
                assert_eq!(row.id, "e1");
                assert_eq!(row.version, 3);
            }
            other => panic!("expected hotel record, got {other:?}"),
        }

        let rec = EntryRec::reply(
            200,
            &hotel_sources_body("prop1", r#""name":"Room 1","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        let record = run(port.get_cashier_record(
            "pms", "pms_hotel_sources", "overview", "prop1", "", "occupancy", "2026-01-01", 1,
        ))
        .expect("cashier hotel sources")
        .expect("pinned hotel sources");
        match record {
            CashierRecord::HotelSources(page) => {
                assert_eq!(page.hotel.id, "prop1");
                assert_eq!(page.metric, "occupancy");
                assert_eq!(page.rows.len(), 1);
            }
            other => panic!("expected hotel sources, got {other:?}"),
        }

        let rec = EntryRec::reply(
            200,
            r##"{"document":{"id":"doc1","property_id":"prop1","guest_account_id":"ga1","kind":"receipt","finance_id":"finance-1","snapshot_json":"{\"total\":1500}","created_at":1767225600000}}"##,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        for app in ["pms", "pos"] {
            assert_eq!(
                run(port.get_cashier_record(
                    app, "pms_receipt", "overview", "doc1", "prop1", "", "", 0,
                )),
                Err(PmsError::NotFound),
                "receipt kind must not resolve under cashier records: {app}"
            );
        }
        assert!(rec.urls().is_empty(), "rejected receipt kind must not reach transport");
    }

    #[test]
    fn rooms_record_route_maps_only_pms_overview_kinds() {
        assert_eq!(
            rooms_record_route("pms", "pms_record", "overview"),
            Ok(RoomsRecordRoute::Room)
        );
        assert_eq!(
            rooms_record_route("pms", "pms_entry", "overview"),
            Ok(RoomsRecordRoute::Entry)
        );
        assert_eq!(
            rooms_record_route("pms", "pms_hotel_sources", "overview"),
            Ok(RoomsRecordRoute::HotelSources)
        );
        assert_eq!(
            rooms_record_route("pms", "pms_hotel_record", "overview"),
            Ok(RoomsRecordRoute::HotelRecord)
        );
        for (app, kind, section) in [
            ("pos", "pms_record", "overview"),
            ("pms", "pms_room", "overview"),
            ("pms", "pms_receipt", "overview"),
            ("pms", "", "overview"),
            ("pms", " pms_record", "overview"),
            ("pms", "PMS_RECORD", "overview"),
            ("pms", "pms_record", "history"),
            ("pms", "pms_record", ""),
            ("pms", "pms_record", "Overview"),
            ("pms", "pms_entry ", "overview"),
            ("pos", "pms_hotel_record", "overview"),
        ] {
            assert_eq!(
                rooms_record_route(app, kind, section),
                Err(PmsError::NotFound),
                "must be not found: {app:?} {kind:?} {section:?}"
            );
        }
        for route in [
            RoomsRecordRoute::Room,
            RoomsRecordRoute::Entry,
            RoomsRecordRoute::HotelSources,
            RoomsRecordRoute::HotelRecord,
        ] {
            assert!(can_rooms_record(route, &["pms.housekeeping".to_owned()]));
            assert!(can_rooms_record(route, &["pms.maintenance".to_owned()]));
            assert!(!can_rooms_record(route, &["pms.frontdesk".to_owned()]));
            assert!(!can_rooms_record(route, &["pms.cashier".to_owned()]));
            assert!(!can_rooms_record(route, &["pms.read".to_owned()]));
            assert!(!can_rooms_record(route, &[]));
        }
    }

    #[test]
    fn http_get_rooms_record_pins_kinds_and_gates_rooms() {
        let housekeeping_room =
            entry_body(&room_row("room")).replace("pms.cashier", "pms.housekeeping");
        let rec = EntryRec::reply(200, &housekeeping_room);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let record = run(port.get_rooms_record(
            "pms", "pms_record", "overview", "r1", "", "", "", 0,
        ))
        .expect("rooms room")
        .expect("pinned room");
        match record {
            RoomsRecord::Room(room) => {
                assert_eq!(room.id, "r1");
                assert_eq!(room.number, "101");
                assert_eq!(room.cleanliness, "dirty");
            }
            other => panic!("expected room, got {other:?}"),
        }
        assert_eq!(rec.urls().len(), 1);
        assert!(rec.urls()[0].contains("view=detail&id=r1"), "{}", rec.urls()[0]);

        let rec = EntryRec::reply(200, &entry_body(&room_row("room")));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_rooms_record("pms", "pms_record", "overview", "r1", "", "", "", 0))
                .expect("cashier-only room denied"),
            None
        );

        let maintenance_room =
            entry_body(&room_row("room")).replace("pms.cashier", "pms.maintenance");
        let rec = EntryRec::reply(200, &maintenance_room);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(matches!(
            run(port.get_rooms_record("pms", "pms_record", "overview", "r1", "", "", "", 0))
                .expect("maintenance room"),
            Some(RoomsRecord::Room(_))
        ));

        let frontdesk_room =
            entry_body(&room_row("room")).replace("pms.cashier", "pms.frontdesk");
        let rec = EntryRec::reply(200, &frontdesk_room);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_rooms_record("pms", "pms_record", "overview", "r1", "", "", "", 0))
                .expect("frontdesk-only room denied"),
            None
        );

        let maintenance_entry =
            entry_body(&entry_row("entry", 1053)).replace("pms.cashier", "pms.maintenance");
        let rec = EntryRec::reply(200, &maintenance_entry);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let record = run(port.get_rooms_record(
            "pms", "pms_entry", "overview", "e1", "", "", "", 0,
        ))
        .expect("rooms entry")
        .expect("pinned entry");
        match record {
            RoomsRecord::Entry(entry) => {
                assert_eq!(entry.id, "e1");
                assert_eq!(entry.account_id, "ga1");
                assert_eq!(entry.total_minor, 1053);
                assert_eq!(entry.currency, "THB");
            }
            other => panic!("expected entry, got {other:?}"),
        }
        assert!(rec.urls()[0].contains("view=detail&id=e1"), "{}", rec.urls()[0]);

        let read_entry =
            entry_body(&entry_row("entry", 1053)).replace("pms.cashier", "pms.read");
        let rec = EntryRec::reply(200, &read_entry);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_rooms_record("pms", "pms_entry", "overview", "e1", "", "", "", 0))
                .expect("read-only entry denied"),
            None
        );

        let housekeeping_stay =
            entry_body(&room_row("stay")).replace("pms.cashier", "pms.housekeeping");
        let rec = EntryRec::reply(200, &housekeeping_stay);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_rooms_record("pms", "pms_record", "overview", "r1", "", "", "", 0))
                .expect("foreign kind room"),
            None
        );

        let rec = EntryRec::reply(200, &housekeeping_room);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        for (app, kind, section) in [
            ("pos", "pms_record", "overview"),
            ("pms", "pms_receipt", "overview"),
            ("pms", "pms_record", "history"),
            ("pms", "pms_entry", ""),
        ] {
            assert_eq!(
                run(port.get_rooms_record(app, kind, section, "r1", "", "", "", 0)),
                Err(PmsError::NotFound),
                "must be not found without fetch: {app:?} {kind:?} {section:?}"
            );
        }
        assert!(rec.urls().is_empty(), "rejected route must not reach transport");

        let rec = EntryRec::reply(
            200,
            &hotel_record_body("prop1", "e1", r#""description":"Minibar","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        assert!(matches!(
            run(port.get_rooms_record(
                "pms", "pms_hotel_record", "overview", "e1", "prop1", "", "", 0,
            )),
            Err(PmsError::Invalid(_))
        ));
        assert!(rec.urls().is_empty(), "hotel record without company must not reach transport");

        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        let record = run(port.get_rooms_record(
            "pms", "pms_hotel_record", "overview", "e1", "prop1", "", "", 0,
        ))
        .expect("rooms hotel record")
        .expect("pinned hotel record");
        match record {
            RoomsRecord::HotelRecord(row) => {
                assert_eq!(row.id, "e1");
                assert_eq!(row.version, 3);
            }
            other => panic!("expected hotel record, got {other:?}"),
        }

        let rec = EntryRec::reply(
            200,
            &hotel_sources_body("prop1", r#""name":"Room 1","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        let record = run(port.get_rooms_record(
            "pms", "pms_hotel_sources", "overview", "prop1", "", "occupancy", "2026-01-01", 1,
        ))
        .expect("rooms hotel sources")
        .expect("pinned hotel sources");
        match record {
            RoomsRecord::HotelSources(page) => {
                assert_eq!(page.hotel.id, "prop1");
                assert_eq!(page.metric, "occupancy");
                assert_eq!(page.rows.len(), 1);
            }
            other => panic!("expected hotel sources, got {other:?}"),
        }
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
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/push"
        );
        assert_eq!(values(&calls[0].2, "x-erpx-context-company"), vec!["company-1"]);
        assert_eq!(values(&calls[0].2, "x-erpx-context-user"), vec!["user-1"]);
        assert_eq!(
            values(&calls[0].2, "x-erpx-context-session"),
            vec!["session-1"]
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
                matches!(run(port.get_push_settings()), Err(PmsError::Unavailable(_))),
                "malformed push settings must fail closed: {body}"
            );
        }
    }

    #[test]
    fn http_push_settings_requires_scoped_context() {
        let body = r#"{"data":{"available":false,"publicKey":null,"preferences":null,"deviceCount":0}}"#;
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), PushRec::new(body));
        assert!(matches!(
            run(port.get_push_settings()),
            Err(PmsError::Invalid(_))
        ));
        assert!(port.transport.calls.lock().expect("calls lock").is_empty());
        let context =
            Context::new("company-1", "assign-1", 1, 1, None, None).expect("context");
        let port =
            HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), PushRec::new(body))
                .with_context(context)
                .with_context_user("user-1");
        assert!(matches!(
            run(port.get_push_settings()),
            Err(PmsError::Invalid(_))
        ));
        assert!(port.transport.calls.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn front_desk_record_target_maps_only_pms_overview_kinds() {
        assert_eq!(
            front_desk_record_target("pms", "pms_record", "overview"),
            Ok(FrontDeskRecordTarget::Stay)
        );
        assert_eq!(
            front_desk_record_target("pms", "pms_entry", "overview"),
            Ok(FrontDeskRecordTarget::Entry)
        );
        assert_eq!(
            front_desk_record_target("pms", "pms_hotel_sources", "overview"),
            Ok(FrontDeskRecordTarget::HotelSources)
        );
        assert_eq!(
            front_desk_record_target("pms", "pms_hotel_record", "overview"),
            Ok(FrontDeskRecordTarget::HotelRecord)
        );
        for (app, kind, section) in [
            ("pos", "pms_record", "overview"),
            ("pms", "pms_room", "overview"),
            ("pms", "pms_receipt", "overview"),
            ("pms", "", "overview"),
            ("pms", " pms_entry", "overview"),
            ("pms", "PMS_ENTRY", "overview"),
            ("pms", "pms_entry", "history"),
            ("pms", "pms_entry", ""),
            ("pms", "pms_entry", "Overview"),
            ("pms", "pms_record ", "overview"),
        ] {
            assert_eq!(
                front_desk_record_target(app, kind, section),
                Err(PmsError::NotFound),
                "must be not found: {app:?} {kind:?} {section:?}"
            );
        }
        assert!(can_front_desk_record(&["pms.frontdesk".to_owned()]));
        assert!(!can_front_desk_record(&["pms.cashier".to_owned()]));
        assert!(!can_front_desk_record(&["pms.read".to_owned()]));
        assert!(!can_front_desk_record(&["pms.reservations".to_owned()]));
        assert!(!can_front_desk_record(&[]));
    }

    #[test]
    fn http_get_front_desk_record_pins_kinds_and_gates_frontdesk() {
        let frontdesk_stay =
            entry_body(&stay_row("stay")).replace("pms.cashier", "pms.frontdesk");
        let rec = EntryRec::reply(200, &frontdesk_stay);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let record = run(port.get_front_desk_record(
            "pms", "pms_record", "overview", "s1", "", "", "", 0,
        ))
        .expect("front desk stay")
        .expect("pinned stay");
        match record {
            FrontDeskRecord::Stay(stay) => {
                assert_eq!(stay.id, "s1");
                assert_eq!(stay.total_minor, 1000);
                assert_eq!(stay.currency, "THB");
            }
            other => panic!("expected stay, got {other:?}"),
        }
        assert_eq!(rec.urls().len(), 1);
        assert!(rec.urls()[0].contains("view=detail&id=s1"), "{}", rec.urls()[0]);

        let foreign_kind =
            entry_body(&stay_row("room")).replace("pms.cashier", "pms.frontdesk");
        let rec = EntryRec::reply(200, &foreign_kind);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_front_desk_record("pms", "pms_record", "overview", "s1", "", "", "", 0))
                .expect("foreign kind stay"),
            None
        );

        let cashier_only = entry_body(&stay_row("stay"));
        let rec = EntryRec::reply(200, &cashier_only);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_front_desk_record("pms", "pms_record", "overview", "s1", "", "", "", 0))
                .expect("cashier stay denied at front desk"),
            None
        );

        let frontdesk_entry =
            entry_body(&entry_row("entry", 1053)).replace("pms.cashier", "pms.frontdesk");
        let rec = EntryRec::reply(200, &frontdesk_entry);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let record = run(port.get_front_desk_record(
            "pms", "pms_entry", "overview", "e1", "", "", "", 0,
        ))
        .expect("front desk entry")
        .expect("pinned entry");
        match record {
            FrontDeskRecord::Entry(entry) => {
                assert_eq!(entry.id, "e1");
                assert_eq!(entry.account_id, "ga1");
                assert_eq!(entry.total_minor, 1053);
                assert_eq!(entry.currency, "THB");
            }
            other => panic!("expected entry, got {other:?}"),
        }
        assert_eq!(rec.urls().len(), 1);
        assert!(rec.urls()[0].contains("view=detail&id=e1"), "{}", rec.urls()[0]);

        let read_only =
            entry_body(&entry_row("entry", 1053)).replace("pms.cashier", "pms.read");
        let rec = EntryRec::reply(200, &read_only);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_front_desk_record("pms", "pms_entry", "overview", "e1", "", "", "", 0))
                .expect("denied entry"),
            None
        );

        let rec = EntryRec::reply(200, &frontdesk_entry);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        for (app, kind, section) in [
            ("pos", "pms_entry", "overview"),
            ("pms", "pms_receipt", "overview"),
            ("pms", "pms_entry", "history"),
            ("pms", "pms_entry", ""),
        ] {
            assert_eq!(
                run(port.get_front_desk_record(app, kind, section, "e1", "", "", "", 0)),
                Err(PmsError::NotFound),
                "must be not found without fetch: {app:?} {kind:?} {section:?}"
            );
        }
        assert!(rec.urls().is_empty(), "rejected route must not reach transport");

        let rec = EntryRec::reply(
            200,
            &hotel_record_body("prop1", "e1", r#""description":"Minibar","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        assert!(matches!(
            run(port.get_front_desk_record(
                "pms", "pms_hotel_record", "overview", "e1", "prop1", "", "", 0,
            )),
            Err(PmsError::Invalid(_))
        ));
        assert!(rec.urls().is_empty(), "hotel record without company must not reach transport");

        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        let record = run(port.get_front_desk_record(
            "pms", "pms_hotel_record", "overview", "e1", "prop1", "", "", 0,
        ))
        .expect("front desk hotel record")
        .expect("pinned hotel record");
        match record {
            FrontDeskRecord::HotelRecord(row) => {
                assert_eq!(row.id, "e1");
                assert_eq!(row.version, 3);
            }
            other => panic!("expected hotel record, got {other:?}"),
        }

        let rec = EntryRec::reply(
            200,
            &hotel_sources_body("prop1", r#""name":"Room 1","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        let record = run(port.get_front_desk_record(
            "pms", "pms_hotel_sources", "overview", "prop1", "", "occupancy", "2026-01-01", 1,
        ))
        .expect("front desk hotel sources")
        .expect("pinned hotel sources");
        match record {
            FrontDeskRecord::HotelSources(page) => {
                assert_eq!(page.hotel.id, "prop1");
                assert_eq!(page.metric, "occupancy");
                assert_eq!(page.rows.len(), 1);
            }
            other => panic!("expected hotel sources, got {other:?}"),
        }

        let rec = EntryRec::reply(
            200,
            &hotel_sources_body("prop1", r#""name":"Room 1","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_work_context(hotel_sources_dept_work());
        assert_eq!(
            run(port.get_front_desk_record(
                "pms", "pms_hotel_sources", "overview", "prop1", "", "occupancy", "2026-01-01", 1,
            )),
            Err(PmsError::Forbidden)
        );
        assert_eq!(
            run(port.get_front_desk_record(
                "pms", "pms_hotel_record", "overview", "e1", "prop1", "", "", 0,
            )),
            Err(PmsError::Forbidden)
        );
        assert!(rec.urls().is_empty(), "department scope must not reach transport");

        let rec = EntryRec::reply(
            200,
            &hotel_sources_body("prop1", r#""name":"Room 1","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_work_context(hotel_sources_work());
        for (metric, business_date, page) in [
            ("bogus", "2026-01-01", 1),
            ("occupancy", "2026-13-01", 1),
            ("occupancy", "2026-01-01", 0),
        ] {
            assert!(matches!(
                run(port.get_front_desk_record(
                    "pms",
                    "pms_hotel_sources",
                    "overview",
                    "prop1",
                    "",
                    metric,
                    business_date,
                    page,
                )),
                Err(PmsError::Invalid(_))
            ));
        }
        assert!(rec.urls().is_empty(), "invalid hotel source request must not reach transport");

        let rec = EntryRec::reply(200, &hotel_sources_body("prop2", r#""net":900"#));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        assert!(matches!(
            run(port.get_front_desk_record(
                "pms", "pms_hotel_sources", "overview", "prop1", "", "occupancy", "2026-01-01", 1,
            )),
            Err(PmsError::Unavailable(_))
        ));

        let rec = EntryRec::reply(
            404,
            r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        assert_eq!(
            run(port.get_front_desk_record(
                "pms", "pms_hotel_record", "overview", "e1", "prop1", "", "", 0,
            ))
            .expect("missing front desk hotel record"),
            None
        );
    }

    #[test]
    fn housekeeping_record_route_maps_only_pms_overview_kinds() {
        assert_eq!(
            housekeeping_record_route("pms", "pms_record", "overview"),
            Ok(HousekeepingRecordRoute::Task)
        );
        assert_eq!(
            housekeeping_record_route("pms", "pms_entry", "overview"),
            Ok(HousekeepingRecordRoute::Entry)
        );
        assert_eq!(
            housekeeping_record_route("pms", "pms_hotel_sources", "overview"),
            Ok(HousekeepingRecordRoute::HotelSources)
        );
        assert_eq!(
            housekeeping_record_route("pms", "pms_hotel_record", "overview"),
            Ok(HousekeepingRecordRoute::HotelRecord)
        );
        for (app, kind, section) in [
            ("pos", "pms_record", "overview"),
            ("pms", "pms_room", "overview"),
            ("pms", "pms_receipt", "overview"),
            ("pms", "", "overview"),
            ("pms", " pms_record", "overview"),
            ("pms", "PMS_RECORD", "overview"),
            ("pms", "pms_record", "history"),
            ("pms", "pms_record", ""),
            ("pms", "pms_record", "Overview"),
            ("pms", "pms_entry ", "overview"),
            ("pos", "pms_hotel_record", "overview"),
            ("pos", "pms_hotel_sources", "overview"),
            ("pms", "pms_hotel_sources", "history"),
            ("pms", "pms_hotel_record", ""),
        ] {
            assert_eq!(
                housekeeping_record_route(app, kind, section),
                Err(PmsError::NotFound),
                "must be not found: {app:?} {kind:?} {section:?}"
            );
        }
        assert!(can_housekeeping_record(
            HousekeepingRecordRoute::Task,
            &["pms.housekeeping".to_owned()]
        ));
        assert!(can_housekeeping_record(
            HousekeepingRecordRoute::Task,
            &["pms.inspect".to_owned()]
        ));
        assert!(!can_housekeeping_record(
            HousekeepingRecordRoute::Task,
            &["pms.frontdesk".to_owned()]
        ));
        assert!(!can_housekeeping_record(
            HousekeepingRecordRoute::Task,
            &["pms.cashier".to_owned()]
        ));
        assert!(!can_housekeeping_record(
            HousekeepingRecordRoute::Task,
            &["pms.reports".to_owned()]
        ));
        assert!(!can_housekeeping_record(
            HousekeepingRecordRoute::Task,
            &["pms.read".to_owned()]
        ));
        assert!(!can_housekeeping_record(HousekeepingRecordRoute::Task, &[]));
        assert!(can_housekeeping_record(
            HousekeepingRecordRoute::Entry,
            &["pms.cashier".to_owned()]
        ));
        assert!(can_housekeeping_record(
            HousekeepingRecordRoute::Entry,
            &["pms.reports".to_owned()]
        ));
        assert!(!can_housekeeping_record(
            HousekeepingRecordRoute::Entry,
            &["pms.housekeeping".to_owned()]
        ));
        assert!(!can_housekeeping_record(
            HousekeepingRecordRoute::Entry,
            &["pms.inspect".to_owned()]
        ));
        assert!(!can_housekeeping_record(
            HousekeepingRecordRoute::Entry,
            &["pms.read".to_owned()]
        ));
        assert!(!can_housekeeping_record(HousekeepingRecordRoute::Entry, &[]));
        for route in [
            HousekeepingRecordRoute::HotelSources,
            HousekeepingRecordRoute::HotelRecord,
        ] {
            assert!(can_housekeeping_record(route, &["pms.housekeeping".to_owned()]));
            assert!(can_housekeeping_record(route, &["pms.inspect".to_owned()]));
            assert!(!can_housekeeping_record(
                route,
                &["pms.frontdesk".to_owned()]
            ));
            assert!(!can_housekeeping_record(route, &["pms.cashier".to_owned()]));
            assert!(!can_housekeeping_record(route, &["pms.reports".to_owned()]));
            assert!(!can_housekeeping_record(route, &["pms.read".to_owned()]));
            assert!(!can_housekeeping_record(route, &[]));
        }
    }

    #[test]
    fn http_get_housekeeping_record_pins_kinds_and_gates_housekeeping() {
        let task_row = |kind: &str| {
            format!(
                r#"{{"id":"t1","kind":"{kind}","version":1,"data":{{"roomId":"r1","type":"departure","date":"2026-01-01","state":"pending","priority":"urgent","assigneeId":"u2","checklist":["Bathroom"],"checked":[],"notes":"","completedBy":""}}}}"#
            )
        };
        let housekeeping_task =
            entry_body(&task_row("task")).replace("pms.cashier", "pms.housekeeping");
        let rec = EntryRec::reply(200, &housekeeping_task);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let record = run(port.get_housekeeping_record(
            "pms", "pms_record", "overview", "t1", "", "", "", 0,
        ))
        .expect("housekeeping task")
        .expect("pinned task");
        match record {
            HousekeepingRecord::Task(task) => {
                assert_eq!(task.id, "t1");
                assert_eq!(task.room_id, "r1");
                assert_eq!(task.state, "pending");
            }
            other => panic!("expected task, got {other:?}"),
        }
        assert_eq!(rec.urls().len(), 1);
        assert!(rec.urls()[0].contains("view=detail&id=t1"), "{}", rec.urls()[0]);

        let rec = EntryRec::reply(200, &entry_body(&task_row("task")));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_housekeeping_record("pms", "pms_record", "overview", "t1", "", "", "", 0))
                .expect("cashier-only task denied"),
            None
        );

        let inspect_task =
            entry_body(&task_row("task")).replace("pms.cashier", "pms.inspect");
        let rec = EntryRec::reply(200, &inspect_task);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let record = run(port.get_housekeeping_record(
            "pms", "pms_record", "overview", "t1", "", "", "", 0,
        ))
        .expect("inspect task")
        .expect("pinned task");
        match record {
            HousekeepingRecord::Task(task) => {
                assert_eq!(task.id, "t1");
            }
            other => panic!("expected task, got {other:?}"),
        }
        assert!(rec.urls()[0].contains("view=detail&id=t1"), "{}", rec.urls()[0]);

        let rec = EntryRec::reply(200, &entry_body(&entry_row("entry", 1053)));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let record = run(port.get_housekeeping_record(
            "pms", "pms_entry", "overview", "e1", "", "", "", 0,
        ))
        .expect("cashier entry")
        .expect("pinned entry");
        match record {
            HousekeepingRecord::Entry(entry) => {
                assert_eq!(entry.id, "e1");
                assert_eq!(entry.account_id, "ga1");
                assert_eq!(entry.total_minor, 1053);
                assert_eq!(entry.currency, "THB");
            }
            other => panic!("expected entry, got {other:?}"),
        }
        assert!(rec.urls()[0].contains("view=detail&id=e1"), "{}", rec.urls()[0]);

        let reports_entry =
            entry_body(&entry_row("entry", 1053)).replace("pms.cashier", "pms.reports");
        let rec = EntryRec::reply(200, &reports_entry);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let record = run(port.get_housekeeping_record(
            "pms", "pms_entry", "overview", "e1", "", "", "", 0,
        ))
        .expect("reports entry")
        .expect("pinned entry");
        match record {
            HousekeepingRecord::Entry(entry) => {
                assert_eq!(entry.id, "e1");
                assert_eq!(entry.total_minor, 1053);
            }
            other => panic!("expected entry, got {other:?}"),
        }
        assert!(rec.urls()[0].contains("view=detail&id=e1"), "{}", rec.urls()[0]);

        let housekeeping_entry =
            entry_body(&entry_row("entry", 1053)).replace("pms.cashier", "pms.housekeeping");
        let rec = EntryRec::reply(200, &housekeeping_entry);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_housekeeping_record("pms", "pms_entry", "overview", "e1", "", "", "", 0))
                .expect("housekeeping-only entry denied"),
            None
        );

        let read_entry =
            entry_body(&entry_row("entry", 1053)).replace("pms.cashier", "pms.read");
        let rec = EntryRec::reply(200, &read_entry);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_housekeeping_record("pms", "pms_entry", "overview", "e1", "", "", "", 0))
                .expect("read-only entry denied"),
            None
        );

        let foreign_kind =
            entry_body(&task_row("room")).replace("pms.cashier", "pms.housekeeping");
        let rec = EntryRec::reply(200, &foreign_kind);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(
            run(port.get_housekeeping_record("pms", "pms_record", "overview", "t1", "", "", "", 0))
                .expect("foreign kind task"),
            None
        );

        let rec = EntryRec::reply(200, &housekeeping_task);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        for (app, kind, section) in [
            ("pos", "pms_record", "overview"),
            ("pms", "pms_receipt", "overview"),
            ("pms", "pms_record", "history"),
            ("pms", "pms_entry", ""),
            ("pos", "pms_hotel_sources", "overview"),
            ("pos", "pms_hotel_record", "overview"),
            ("pms", "pms_hotel_sources", "history"),
        ] {
            assert_eq!(
                run(port.get_housekeeping_record(
                    app, kind, section, "t1", "prop1", "occupancy", "2026-01-01", 1,
                )),
                Err(PmsError::NotFound),
                "must be not found without fetch: {app:?} {kind:?} {section:?}"
            );
        }
        assert!(rec.urls().is_empty(), "rejected route must not reach transport");

        let rec = EntryRec::reply(
            200,
            &hotel_record_body("prop1", "e1", r#""description":"Minibar","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        assert!(matches!(
            run(port.get_housekeeping_record(
                "pms", "pms_hotel_record", "overview", "e1", "prop1", "", "", 0,
            )),
            Err(PmsError::Invalid(_))
        ));
        assert!(
            rec.urls().is_empty(),
            "hotel record without company must not reach transport"
        );

        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        let record = run(port.get_housekeeping_record(
            "pms", "pms_hotel_record", "overview", "e1", "prop1", "", "", 0,
        ))
        .expect("housekeeping hotel record")
        .expect("pinned hotel record");
        match record {
            HousekeepingRecord::HotelRecord(row) => {
                assert_eq!(row.id, "e1");
                assert_eq!(row.version, 3);
            }
            other => panic!("expected hotel record, got {other:?}"),
        }

        let rec = EntryRec::reply(
            200,
            &hotel_sources_body("prop1", r#""name":"Room 1","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        let record = run(port.get_housekeeping_record(
            "pms", "pms_hotel_sources", "overview", "prop1", "", "occupancy", "2026-01-01", 1,
        ))
        .expect("housekeeping hotel sources")
        .expect("pinned hotel sources");
        match record {
            HousekeepingRecord::HotelSources(page) => {
                assert_eq!(page.hotel.id, "prop1");
                assert_eq!(page.metric, "occupancy");
                assert_eq!(page.rows.len(), 1);
            }
            other => panic!("expected hotel sources, got {other:?}"),
        }
    }

    fn guest_account_row(kind: &str) -> String {
        format!(
            r#"{{"id":"ga1","kind":"{kind}","version":1,"data":{{"name":"101 · 1","guestId":"g1","reservationId":"r1","state":"open","due":100,"advance":0,"deposit":50}}}}"#
        )
    }

    #[test]
    fn http_get_guest_account_pins_account_and_maps_errors() {
        let records = format!("{},{}", guest_account_row("guest_account"), entry_row("entry", 1053));
        let rec = EntryRec::reply(200, &entry_body(&records));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let detail = run(port.get_guest_account("ga1"))
            .expect("guest account")
            .expect("pinned guest account");
        assert_eq!(detail.account.id, "ga1");
        assert_eq!(detail.account.due_minor, Some(100));
        assert_eq!(detail.account.deposit_minor, Some(50));
        assert_eq!(detail.account.currency, "THB");
        assert_eq!(detail.entries.len(), 1);
        assert_eq!(detail.entries[0].id, "e1");
        assert_eq!(detail.entries[0].account_id, "ga1");
        assert_eq!(rec.urls().len(), 1);
        assert!(rec.urls()[0].contains("view=detail&id=ga1"), "{}", rec.urls()[0]);

        let rec = EntryRec::reply(200, &entry_body(&guest_account_row("stay")));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_guest_account("ga1")).expect("foreign kind"), None);

        let rec = EntryRec::reply(200, &entry_body(""));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(matches!(
            run(port.get_guest_account("ga1")),
            Err(PmsError::Unavailable(_))
        ));

        let denied = entry_body(&records).replace("pms.cashier", "pms.frontdesk");
        let rec = EntryRec::reply(200, &denied);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        let detail = run(port.get_guest_account("ga1"))
            .expect("non-financial guest account")
            .expect("account without financial facts");
        assert_eq!(detail.account.due_minor, None);
        assert!(detail.entries.is_empty(), "entries must stay hidden without financial permission");

        let no_property = entry_body(&records).replace("\"version\":1,\"config\"", "\"config\"");
        let rec = EntryRec::reply(200, &no_property);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(matches!(
            run(port.get_guest_account("ga1")),
            Err(PmsError::Unavailable(_))
        ));

        let rec = EntryRec::reply(200, &entry_body(&records));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let long = "x".repeat(129);
        for id in ["", "ga\u{1}1", long.as_str()] {
            assert!(
                matches!(run(port.get_guest_account(id)), Err(PmsError::Invalid(_))),
                "must be invalid: {id:?}"
            );
        }
        assert!(rec.urls().is_empty(), "malformed id must not reach transport");

        let rec = EntryRec::reply(
            404,
            r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_guest_account("ga1")).expect("missing account"), None);

        let rec = EntryRec::reply(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"no"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_guest_account("ga1")), Err(PmsError::Forbidden));
    }

    fn stay_row(kind: &str) -> String {
        format!(
            r#"{{"id":"s1","kind":"{kind}","version":1,"data":{{"state":"in_house","guestId":"g1","reservationId":"r1","roomId":"room1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"prices":[{{"total":1000}}]}}}}"#
        )
    }

    #[test]
    fn http_get_stay_pins_stay_and_maps_errors() {
        let rec = EntryRec::reply(200, &entry_body(&stay_row("stay")));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let stay = run(port.get_stay("s1")).expect("stay").expect("pinned stay");
        assert_eq!(stay.id, "s1");
        assert_eq!(stay.reservation_id, "r1");
        assert_eq!(stay.total_minor, 1000);
        assert_eq!(stay.currency, "THB");
        assert!(stay.permissions.contains(&"pms.cashier".to_owned()));
        assert_eq!(rec.urls().len(), 1);
        assert!(rec.urls()[0].contains("view=detail&id=s1"), "{}", rec.urls()[0]);

        let rec = EntryRec::reply(200, &entry_body(&stay_row("reservation")));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_stay("s1")).expect("foreign kind"), None);

        let rec = EntryRec::reply(200, &entry_body(""));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(matches!(
            run(port.get_stay("s1")),
            Err(PmsError::Unavailable(_))
        ));

        let no_property = entry_body(&stay_row("stay")).replace("\"version\":1,\"config\"", "\"config\"");
        let rec = EntryRec::reply(200, &no_property);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(matches!(
            run(port.get_stay("s1")),
            Err(PmsError::Unavailable(_))
        ));

        let rec = EntryRec::reply(200, &entry_body(&stay_row("stay")));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let long = "x".repeat(129);
        for id in ["", "s\u{1}1", long.as_str()] {
            assert!(
                matches!(run(port.get_stay(id)), Err(PmsError::Invalid(_))),
                "must be invalid: {id:?}"
            );
        }
        assert!(rec.urls().is_empty(), "malformed id must not reach transport");

        let rec = EntryRec::reply(
            404,
            r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_stay("s1")).expect("missing stay"), None);

        let rec = EntryRec::reply(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"no"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_stay("s1")), Err(PmsError::Forbidden));
    }

    fn hotel_sources_work() -> WorkContext {
        WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            None,
            None,
            None,
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            Some("North".to_owned()),
        )
    }

    fn hotel_sources_dept_work() -> WorkContext {
        WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            None,
            None,
            Some("ops".to_owned()),
            None,
        )
        .with_company(
            Some("company:acme:north".to_owned()),
            Some("north".to_owned()),
            Some("North".to_owned()),
        )
    }

    fn hotel_sources_body(hotel_id: &str, row_data: &str) -> String {
        format!(
            r#"{{"data":{{"hotel":{{"id":"{hotel_id}","name":"Hotel","branchId":"b1","businessDate":"2026-01-01","state":"open","capacity":10,"sold":5,"inspected":2,"roomCount":10,"arrivals":1,"departures":2,"currency":"THB","occupancy":0.5,"roomRevenue":9000,"adr":1800.0,"revpar":900.0,"receivable":100,"advance":50,"deposit":25}},"metric":"occupancy","rows":[{{"id":"e1","kind":"entry","version":3,"data":{{{row_data}}}}}],"page":1,"hasNext":true}}}}"#
        )
    }

    #[test]
    fn http_get_hotel_sources_reads_front_home_leg_and_pins_hotel() {
        let rec = EntryRec::reply(
            200,
            &hotel_sources_body("prop1", r#""name":"Room 1","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_work_context(hotel_sources_work());
        let page = run(port.get_hotel_sources("prop1", "occupancy", "2026-01-01", 1))
            .expect("hotel sources");
        assert_eq!(page.hotel.id, "prop1");
        assert_eq!(page.hotel.capacity, 10);
        assert_eq!(page.hotel.sold, 5);
        assert_eq!(page.hotel.occupancy, Some(0.5));
        assert_eq!(page.hotel.room_revenue, Some(9000));
        assert_eq!(page.metric, "occupancy");
        assert_eq!(page.page, 1);
        assert!(page.has_next);
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].id, "e1");
        assert_eq!(page.rows[0].kind, "entry");
        assert_eq!(page.rows[0].version, 3);
        assert_eq!(page.rows[0].data.get("net").and_then(Value::as_i64), Some(900));
        assert_eq!(rec.urls().len(), 1);
        assert_eq!(
            rec.urls()[0],
            "http://127.0.0.1:4100/api/v1/front/acme/north/pms/home/hotel-sources/prop1?metric=occupancy&businessDate=2026-01-01&page=1"
        );

        let rec = EntryRec::reply(200, &hotel_sources_body("prop2", r#""net":900"#));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        assert!(matches!(
            run(port.get_hotel_sources("prop1", "occupancy", "2026-01-01", 1)),
            Err(PmsError::Unavailable(_))
        ));

        let rec = EntryRec::reply(
            200,
            &hotel_sources_body("prop1", r#""net":900"#)
                .replace("\"businessDate\":\"2026-01-01\"", "\"businessDate\":\"2026-01-02\""),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        assert!(matches!(
            run(port.get_hotel_sources("prop1", "occupancy", "2026-01-01", 1)),
            Err(PmsError::Unavailable(_))
        ));

        let rec = EntryRec::reply(200, &hotel_sources_body("prop1", r#""email":"a@b.c"#));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        assert!(matches!(
            run(port.get_hotel_sources("prop1", "occupancy", "2026-01-01", 1)),
            Err(PmsError::Unavailable(_))
        ));

        let rec = EntryRec::reply(
            409,
            r#"{"error":{"code":"PMS_BUSINESS_DATE_CHANGED","message":"changed"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        assert!(matches!(
            run(port.get_hotel_sources("prop1", "occupancy", "2026-01-01", 1)),
            Err(PmsError::Conflict(_))
        ));

        let rec = EntryRec::reply(200, &hotel_sources_body("prop1", r#""net":900"#));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        assert!(matches!(
            run(port.get_hotel_sources("prop1", "bogus", "2026-01-01", 1)),
            Err(PmsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.get_hotel_sources("prop1", "occupancy", "2026-01-01", 1)),
            Err(PmsError::Invalid(_))
        ));
        assert!(rec.urls().is_empty());

        let rec = EntryRec::reply(200, &hotel_sources_body("prop1", r#""net":900"#));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_work_context(hotel_sources_dept_work());
        assert_eq!(
            run(port.get_hotel_sources("prop1", "occupancy", "2026-01-01", 1)),
            Err(PmsError::Forbidden)
        );
        assert!(rec.urls().is_empty(), "department scope must not reach transport");
    }

    fn hotel_record_body(property_id: &str, record_id: &str, row_data: &str) -> String {
        format!(
            r#"{{"data":{{"snapshot":{{"property":{{"id":"{property_id}","version":2}},"records":[{{"id":"{record_id}","kind":"entry","version":3,"data":{{{row_data}}}}}]}}}}}}"#
        )
    }

    #[test]
    fn http_get_hotel_record_reads_front_home_leg_and_pins_record_and_hotel() {
        let rec = EntryRec::reply(
            200,
            &hotel_record_body("prop1", "e1", r#""description":"Minibar","net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_work_context(hotel_sources_work());
        let record = run(port.get_hotel_record("e1", "prop1"))
            .expect("hotel record")
            .expect("pinned record");
        assert_eq!(record.id, "e1");
        assert_eq!(record.kind, "entry");
        assert_eq!(record.version, 3);
        assert_eq!(
            record.data.get("net").and_then(Value::as_i64),
            Some(900)
        );
        assert_eq!(rec.urls().len(), 1);
        assert_eq!(
            rec.urls()[0],
            "http://127.0.0.1:4100/api/v1/front/acme/north/pms/home/hotel-record/e1?property=prop1"
        );

        let rec = EntryRec::reply(
            200,
            &hotel_record_body("prop2", "e1", r#""net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        assert!(matches!(
            run(port.get_hotel_record("e1", "prop1")),
            Err(PmsError::Unavailable(_))
        ));

        let rec = EntryRec::reply(
            200,
            &hotel_record_body("prop1", "e2", r#""net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        assert!(matches!(
            run(port.get_hotel_record("e1", "prop1")),
            Ok(None)
        ));

        let rec = EntryRec::reply(
            200,
            &hotel_record_body(
                "prop1",
                "e1",
                r#""description":"Minibar","net":900,"sourceKey":"pos","currency":"THB","method":"cash""#,
            ),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        let record = run(port.get_hotel_record("e1", "prop1"))
            .expect("hotel record")
            .expect("pinned record");
        assert_eq!(record.data.get("sourceKey").and_then(Value::as_str), Some("pos"));
        assert_eq!(record.data.get("currency").and_then(Value::as_str), Some("THB"));
        assert_eq!(record.data.get("method").and_then(Value::as_str), Some("cash"));

        let rec = EntryRec::reply(
            404,
            r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        assert!(matches!(
            run(port.get_hotel_record("e1", "prop1")),
            Ok(None)
        ));

        let rec = EntryRec::reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        assert!(matches!(
            run(port.get_hotel_record("e1", "prop1")),
            Err(PmsError::NotFound)
        ));

        let rec = EntryRec::reply(
            409,
            r#"{"error":{"code":"PMS_BUSINESS_DATE_CHANGED","message":"changed"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_work_context(hotel_sources_work());
        assert!(matches!(
            run(port.get_hotel_record("e1", "prop1")),
            Err(PmsError::Conflict(_))
        ));

        let rec = EntryRec::reply(
            200,
            &hotel_record_body("prop1", "e1", r#""net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        assert!(matches!(
            run(port.get_hotel_record("e1", "")),
            Err(PmsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.get_hotel_record("e1", "prop1")),
            Err(PmsError::Invalid(_))
        ));
        assert!(rec.urls().is_empty());

        let rec = EntryRec::reply(
            200,
            &hotel_record_body("prop1", "e1", r#""net":900"#),
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_work_context(hotel_sources_dept_work());
        assert_eq!(
            run(port.get_hotel_record("e1", "prop1")),
            Err(PmsError::Forbidden)
        );
        assert!(rec.urls().is_empty(), "department scope must not reach transport");
    }

    fn settings_body(hotel_id: &str) -> String {
        format!(
            r#"{{"data":{{"snapshot":{{"property":{{"id":"{hotel_id}","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{{"currency":"THB","taxBps":700,"serviceBps":1000}}}},"records":[]}},"properties":[{{"id":"{hotel_id}","name":"Hotel","branchId":"b1","state":"open","businessDate":"2026-01-01"}}],"defaultDate":"2026-01-01","readiness":[],"permissions":["pms.cashier"],"userId":"u1"}},"context":{{}}}}"#
        )
    }

    #[test]
    fn http_get_settings_pins_hotel_and_never_falls_back_to_first() {
        let rec = EntryRec::reply(200, &settings_body("prop1"));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let page = run(port.get_settings(Some("prop1"))).expect("hotel settings");
        assert_eq!(
            page.property.expect("pinned hotel").id,
            "prop1"
        );
        assert_eq!(rec.urls().len(), 1);
        assert!(
            rec.urls()[0].contains("view=setup&property=prop1"),
            "{}",
            rec.urls()[0]
        );

        let rec = EntryRec::reply(200, &settings_body("prop2"));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(matches!(
            run(port.get_settings(Some("prop1"))),
            Err(PmsError::Unavailable(_))
        ));

        let rec = EntryRec::reply(200, &settings_body("prop1"));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        assert!(matches!(
            run(port.get_settings(Some(" prop1 "))),
            Err(PmsError::Unavailable(_))
        ));
        assert_eq!(rec.urls().len(), 1);
        assert!(
            rec.urls()[0].contains("view=setup&property=%20prop1%20"),
            "{}",
            rec.urls()[0]
        );

        let rec = EntryRec::reply(200, &settings_body("prop1"));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        for id in ["", "   "] {
            assert!(
                matches!(run(port.get_settings(Some(id))), Err(PmsError::Invalid(_))),
                "must be invalid: {id:?}"
            );
        }
        assert!(rec.urls().is_empty());
    }

    #[test]
    fn http_get_entry_rejects_malformed_id_without_transport() {
        let rec = Rec::default();
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let long = "x".repeat(129);
        for id in ["", "e\u{1}1", long.as_str()] {
            assert!(
                matches!(run(port.get_entry(id)), Err(PmsError::Invalid(_))),
                "must be invalid: {id:?}"
            );
        }
        assert_eq!(rec.calls.lock().expect("calls lock").len(), 0);
    }

    fn room_row(kind: &str) -> String {
        format!(
            r#"{{"id":"r1","kind":"{kind}","version":1,"data":{{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"dirty","dnd":false}}}}"#
        )
    }

    #[test]
    fn http_get_room_pins_room_and_maps_errors() {
        let rec = EntryRec::reply(200, &entry_body(&room_row("room")));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let room = run(port.get_room("r1")).expect("room").expect("pinned room");
        assert_eq!(room.id, "r1");
        assert_eq!(room.number, "101");
        assert_eq!(room.cleanliness, "dirty");
        assert_eq!(rec.urls().len(), 1);
        assert!(rec.urls()[0].contains("view=detail&id=r1"), "{}", rec.urls()[0]);

        let rec = EntryRec::reply(200, &entry_body(&room_row("stay")));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_room("r1")).expect("foreign kind"), None);

        let rec = EntryRec::reply(200, &entry_body(""));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(matches!(
            run(port.get_room("r1")),
            Err(PmsError::Unavailable(_))
        ));

        let no_property_version =
            entry_body(&room_row("room")).replace("\"version\":1,\"config\"", "\"config\"");
        let rec = EntryRec::reply(200, &no_property_version);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(matches!(
            run(port.get_room("r1")),
            Err(PmsError::Unavailable(_))
        ));

        let rec = EntryRec::reply(
            404,
            r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_room("r1")).expect("missing room"), None);

        let rec = EntryRec::reply(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"no"}}"#,
        );
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert_eq!(run(port.get_room("r1")), Err(PmsError::Forbidden));
    }

    #[test]
    fn http_get_room_rejects_malformed_id_without_transport() {
        let rec = Rec::default();
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let long = "x".repeat(129);
        for id in ["", "r\u{1}1", long.as_str()] {
            assert!(
                matches!(run(port.get_room(id)), Err(PmsError::Invalid(_))),
                "must be invalid: {id:?}"
            );
        }
        assert_eq!(rec.calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn http_list_tasks_reads_native_rooms_board_section() {
        let body = r##"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"t1","kind":"task","version":1,"updatedAt":100,"data":{"roomId":"r1","type":"departure","date":"2026-01-01","state":"pending","priority":"urgent","assigneeId":"u2","checklist":["Bathroom"],"checked":[],"notes":"","completedBy":""}},{"id":"r1","kind":"room","version":1,"updatedAt":100,"data":{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"dirty","dnd":false}}],"listMeta":{"section":"housekeeping","kind":"room","ids":["r1"],"from":"2025-12-02","to":"2026-03-02","page":1,"q":"","status":"dirty","building":"","floor":"","typeId":"","hasNext":false}},"defaultDate":"2026-01-01","permissions":["pms.housekeeping"],"userId":"u1","staff":[{"id":"u2","name":"Bea"}]},"context":{}}"##;
        let rec = EntryRec::reply(200, body);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let filter = RoomFilter::new(
            "dirty".to_owned(),
            String::new(),
            String::new(),
            String::new(),
            None,
            None,
            None,
        )
        .expect("filter");
        let page = run(port.list_tasks_in(&filter, Some("1"))).expect("tasks");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "t1");
        assert_eq!(page.rooms.len(), 1);
        assert_eq!(page.rooms[0].cleanliness, "dirty");
        assert_eq!(page.permissions, vec!["pms.housekeeping".to_owned()]);
        assert_eq!(
            rec.urls(),
            vec![
                "http://127.0.0.1:4100/api/v1/holdings/acme/pms/rooms?section=housekeeping&status=dirty&page=1"
                    .to_owned()
            ]
        );
    }

    fn report_body(hotel_id: &str, from: &str, to: &str) -> String {
        format!(
            r#"{{"data":{{"property":{{"id":"{hotel_id}","name":"Hotel One","branchId":"br1","state":"open","businessDate":"2026-01-02"}},"businessDate":"2026-01-02","currency":"THB","from":"{from}","to":"{to}","days":[{{"date":"2026-01-01","capacity":10,"sold":5,"roomRevenue":500000,"netRevenue":540000,"tax":37800,"refunds":0,"cancellations":1,"noShows":0}},{{"date":"2026-01-02","capacity":10,"sold":8,"roomRevenue":800000,"netRevenue":860000,"tax":60200,"refunds":12000,"cancellations":0,"noShows":1}}],"totals":{{"capacity":20,"sold":13,"roomRevenue":1300000,"netRevenue":1400000,"tax":98000,"refunds":12000,"cancellations":1,"noShows":1,"occupancy":0.65,"adr":100000,"revpar":65000}},"flow":{{"arrivals":3,"departures":2,"inHouse":7}},"balances":{{"source":"pms_guest_accounts","due":250000,"advance":40000,"deposit":30000,"totalAccounts":9,"openAccounts":4,"creditAccounts":1,"accountsWithDue":2}},"financeBalances":{{"receivable":250000,"advance":-40000,"deposit":-30000,"refundPayable":-12000,"unallocated":0}},"nightAudit":{{"businessDate":"2026-01-02","nightState":null,"jobState":"completed","ready":true,"blockers":[]}},"asOf":"2026-01-03T00:00:00Z","pace":{{"current":{{"asOf":"2026-01-03T00:00:00Z","coverageSince":null,"covered":true,"reservations":12,"roomNights":30,"quotedTotal":3000000}},"previous":{{"asOf":"2025-12-27T00:00:00Z","coverageSince":"2025-12-01T00:00:00Z","covered":true,"reservations":10,"roomNights":25,"quotedTotal":2400000}},"netPickup":{{"reservations":2,"roomNights":5,"quotedTotal":600000}}}},"channels":[{{"source":"direct","reservations":8,"roomNights":20,"quotedTotal":2000000,"cancelled":1,"noShows":0,"recentPickup":2,"unknownCreation":0}}]}},"context":{{}}}}"#
        )
    }

    #[test]
    fn http_report_range_rejects_mismatched_hotel_and_range() {
        let filter = ReportFilter::new(
            "prop1".to_owned(),
            "2026-01-01".to_owned(),
            "2026-01-02".to_owned(),
        )
        .expect("filter");
        let rec = EntryRec::reply(200, &report_body("prop1", "2026-01-01", "2026-01-02"));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        let report = run(port.report_range_in(&filter)).expect("range report");
        assert_eq!(report.property_id, "prop1");
        assert_eq!(report.from, "2026-01-01");
        assert_eq!(report.to, "2026-01-02");
        let rec = EntryRec::reply(200, &report_body("prop9", "2026-01-01", "2026-01-02"));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(
            matches!(
                run(port.report_range_in(&filter)),
                Err(PmsError::Unavailable(ref msg)) if msg.as_str() == "mismatched hotel id in PMS response"
            ),
            "mismatched hotel id must fail closed"
        );
        let rec = EntryRec::reply(200, &report_body("prop1", "2026-01-02", "2026-01-03"));
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec);
        assert!(
            matches!(
                run(port.report_range_in(&filter)),
                Err(PmsError::Unavailable(ref msg)) if msg.as_str() == "mismatched report range in PMS response"
            ),
            "mismatched report range must fail closed"
        );
    }

    #[test]
    fn http_counter_refund_requires_exact_kind_and_company_context() {
        let row = r#""row":{"id":"crf1","property_id":"prop1","guest_account_id":"ga1","amount_minor":1500,"refund_amount_minor":1200,"refund_state":"requested","last_error":null,"refund_reason":"Guest left early","payer_email":"ada@example.com"}"#;
        let exact = format!(r#"{{"data":{{"kind":"pms_counter_refund","refundKind":"counter",{row}}},"context":{{}}}}"#);
        let ctx = Context::new("co1", "asg1", 7, 3, None, None).expect("company context");
        let rec = EntryRec::reply(200, &exact);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx.clone());
        let got = run(port.get_counter_refund("crf1")).expect("exact counter refund");
        assert_eq!(got.map(|item| item.id), Some("crf1".to_owned()));
        assert_eq!(
            rec.urls(),
            vec![
                "http://127.0.0.1:4100/api/v1/holdings/acme/record-details?kind=pms_counter_refund&id=crf1"
                    .to_owned()
            ]
        );
        for body in [
            format!(r#"{{"data":{{"refundKind":"counter",{row}}},"context":{{}}}}"#),
            format!(r#"{{"data":{{"kind":"pms_counter_refund",{row}}},"context":{{}}}}"#),
        ] {
            let rec = EntryRec::reply(200, &body);
            let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
                .with_context(ctx.clone());
            assert!(
                matches!(run(port.get_counter_refund("crf1")), Err(PmsError::Unavailable(_))),
                "missing kind must deny"
            );
        }
        let work = WorkContext::new(
            true,
            vec!["finance.approve".to_owned()],
            vec!["pms".to_owned()],
            None,
            Some("bkk".to_owned()),
            None,
            None,
        );
        let rec = EntryRec::reply(200, &exact);
        let port = HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx)
            .with_work_context(work);
        assert_eq!(run(port.get_counter_refund("crf1")), Err(PmsError::Forbidden));
        assert!(rec.urls().is_empty());
    }
}

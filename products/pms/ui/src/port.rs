use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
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
    pub from: String,
    pub to: String,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RateOption {
    pub id: String,
    pub name: String,
    pub type_id: String,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReservationPage {
    pub items: Vec<Reservation>,
    pub next_cursor: Option<String>,
    pub stays: Vec<Stay>,
    pub guests: Vec<GuestOption>,
    pub room_types: Vec<RoomTypeOption>,
    pub rates: Vec<RateOption>,
    pub permissions: Vec<String>,
    pub business_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReservationDetail {
    pub reservation: Reservation,
    pub stays: Vec<Stay>,
    pub rooms: Vec<Room>,
    pub permissions: Vec<String>,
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
pub enum PmsError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for PmsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PmsError::Unauthorized => write!(f, "unauthorized"),
            PmsError::NotFound => write!(f, "not found"),
            PmsError::Unavailable(message) => write!(f, "unavailable: {message}"),
            PmsError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for PmsError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, PmsError>> + Send + 'a>>;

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

pub fn can_cashier(permissions: &[String]) -> bool {
    has_perm(permissions, "pms.cashier")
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
    state == "blocked"
}

pub fn can_reservation_cancel(state: &str, has_booking_policy: bool) -> bool {
    state == "confirmed" && !has_booking_policy
}

pub fn can_reservation_no_show(state: &str) -> bool {
    state == "confirmed"
}

pub fn can_charge_add(state: &str) -> bool {
    state == "open" || state == "credit"
}

pub fn can_shift_close(state: &str) -> bool {
    state == "open"
}

pub fn can_shift_review(state: &str, user_id: &str, current_user_id: &str) -> bool {
    state == "closed" && !current_user_id.is_empty() && user_id != current_user_id
}

pub const MAX_CASH_MOVE_MINOR: i64 = 999_999_999;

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
        return Some(0);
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
    stay_version: Option<i64>,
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
    let mut input = serde_json::json!({
        "id": stay_id,
        "roomId": room_id,
        "reason": reason,
    });
    if let Some(version) = stay_version {
        input["expectedStayVersion"] = Value::from(version);
    }
    Ok(input)
}

fn void_input(
    stay_id: &str,
    reason: &str,
    stay_version: Option<i64>,
    message: &str,
) -> Result<Value, PmsError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 2000 {
        return Err(PmsError::Invalid(message.into()));
    }
    let mut input = serde_json::json!({"id": stay_id, "reason": reason});
    if let Some(version) = stay_version {
        input["expectedVersion"] = Value::from(version);
    }
    Ok(input)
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
            serde_json::json!({ "id": intent.stay_id })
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

#[derive(Clone, Debug, PartialEq, Eq)]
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
        rooms: Vec<ReservationLineInput>,
    },
    ReservationCancel { reservation_id: String, reason: String },
    ReservationNoShow { reservation_id: String, reason: String },
    ChargeAdd { account_id: String, price_minor: i64, description: String },
    ShiftOpen { name: String, opening_minor: i64 },
    CashMove { shift_id: String, amount_minor: i64, reason: String },
    ShiftClose { shift_id: String, counted_minor: i64, handover: String },
    ShiftReview { shift_id: String },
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
            SectionAction::ChargeAdd { .. } => "charge.add",
            SectionAction::ShiftOpen { .. } => "shift.open",
            SectionAction::CashMove { .. } => "cash.move",
            SectionAction::ShiftClose { .. } => "shift.close",
            SectionAction::ShiftReview { .. } => "shift.review",
            SectionAction::GuestSave { .. } => "guest.save",
            SectionAction::ServiceRequest { .. } => "guest.service_request",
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
            SectionAction::ChargeAdd { account_id, .. } => Some(account_id),
            SectionAction::CashMove { shift_id, .. }
            | SectionAction::ShiftClose { shift_id, .. }
            | SectionAction::ShiftReview { shift_id } => Some(shift_id),
            SectionAction::GuestSave { id, .. } => id.as_deref(),
            SectionAction::ServiceRequest { guest_id, .. } => Some(guest_id),
            SectionAction::ShiftOpen { .. }
            | SectionAction::NightStart
            | SectionAction::ReservationCreate { .. } => None,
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
            SectionAction::ChargeAdd { .. } => Some("guest_account"),
            SectionAction::ShiftOpen { .. } => None,
            SectionAction::CashMove { .. }
            | SectionAction::ShiftClose { .. }
            | SectionAction::ShiftReview { .. } => Some("shift"),
            SectionAction::GuestSave { id: Some(_), .. } => Some("guest"),
            SectionAction::ServiceRequest { .. } => Some("guest"),
            SectionAction::NightStart
            | SectionAction::ReservationCreate { .. }
            | SectionAction::GuestSave { id: None, .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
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

pub fn build_section_command(
    property_id: &str,
    property_version: i64,
    record_version: Option<i64>,
    intent: &SectionIntent,
) -> Result<Value, PmsError> {
    if !valid_id(property_id) || property_version < 1 {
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
        SectionAction::ReservationCreate { guest_id, guest, source, rooms } => {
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
                input["expectedVersion"] = Value::from(version);
            }
            input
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
    };
    Ok(serde_json::json!({
        "operation": intent.action.operation(),
        "propertyId": property_id,
        "expectedVersion": property_version,
        "input": input,
    }))
}

pub trait PmsPort: Send + Sync {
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
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpPmsPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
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
            "{}/api/v1/holdings/{}/pms{}",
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
            401 | 403 => PmsError::Unauthorized,
            404 => PmsError::NotFound,
            400 | 409 | 422 => PmsError::Invalid(message),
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
                status, message, ..
            } => match status {
                401 | 403 => PmsError::Unauthorized,
                404 => PmsError::NotFound,
                400 | 422 => PmsError::Invalid(message),
                _ => PmsError::Unavailable(message),
            },
        }
    }
}

fn bad(message: &str) -> PmsError {
    PmsError::Unavailable(message.to_owned())
}

fn data_of(body: &str) -> Result<Value, PmsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PmsError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| PmsError::Unavailable("missing data envelope".into()))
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
    Ok(Room {
        id,
        number: req_text(data, &["number"], true, "room number")?.to_owned(),
        type_id: req_text(data, &["typeId"], true, "room type")?.to_owned(),
        building: req_text(data, &["building"], false, "building")?.to_owned(),
        floor: req_text(data, &["floor"], false, "floor")?.to_owned(),
        cleanliness: req_text(data, &["cleanliness", "state"], true, "cleanliness")?.to_owned(),
        active,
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
    Ok(MaintenanceBlock {
        id,
        name: opt_text_of(data, "name", "block name")?,
        room_id: opt_text_of(data, "roomId", "block room")?,
        from: opt_text_of(data, "from", "block start")?,
        to: opt_text_of(data, "to", "block end")?,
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
        opening_minor: data
            .get("opening")
            .and_then(Value::as_i64)
            .unwrap_or(0),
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
        capacity: data.get("capacity").and_then(Value::as_i64).unwrap_or(0),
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
        None | Some(Value::Null) => true,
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
    let mut params = vec![
        "view=list".to_owned(),
        "section=housekeeping".to_owned(),
    ];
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
    Ok(format!("?{}", params.join("&")))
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
    let items = page_of(tasks_of(snapshot)?, &meta, |task| task.id.as_str())?;
    let (business_date, property_state) = property_view_of(snapshot)?;
    Ok(HousekeepingPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
        rooms: rooms_of(snapshot)?,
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
            permissions: Vec::new(),
            business_date: String::new(),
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
    let (business_date, _) = property_view_of(snapshot)?;
    Ok(ReservationPage {
        items,
        next_cursor: next_cursor_of(&meta)?,
        stays: stays_of(snapshot, &permissions)?,
        guests,
        room_types: room_types_of(snapshot)?,
        rates: rates_of(snapshot)?,
        permissions,
        business_date,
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

impl<T: Transport + Send + Sync> PmsPort for HttpPmsPort<T> {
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
            if id.is_empty() {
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
            Ok(Some(room_of(row)?))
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
            if id.is_empty() {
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
            let (property_id, property_version, stay_version) =
                self.stay_facts(&intent.stay_id)?;
            let command =
                build_stay_command(&property_id, property_version, Some(stay_version), intent)?;
            let reply = self.post("", &command.to_string(), &intent.key)?;
            data_of(&reply.body)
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

    fn get_shift<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Shift>> {
        Box::pin(async move {
            if id.is_empty() {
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
            Ok(Some(ReservationDetail {
                reservation: reservation_of(row, &guests)?,
                stays: stays_for_reservation(snapshot, id, &permissions)?,
                rooms: rooms_of(snapshot)?,
                permissions,
            }))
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
            if id.is_empty() {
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
            let permissions = permissions_of(&data)?;
            let currency = currency_of(snapshot)
                .ok_or_else(|| bad("missing currency in PMS response"))?;
            let account = account_of(row, &currency, can_financial(&permissions))?;
            let entries: Vec<Entry> = entries_of(snapshot)?
                .into_iter()
                .filter(|entry| entry.account_id == id)
                .collect();
            Ok(Some(GuestAccountDetail { account, entries }))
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
            let (property_id, property_version, record_version) =
                match intent.action.target_kind() {
                    Some(kind) => {
                        let target = intent.action.target_id().unwrap_or_default();
                        self.record_facts(target, kind)?
                    }
                    None => {
                        let suffix = match &intent.action {
                            SectionAction::NightStart => {
                                section_suffix("night-audit", None, &["dayControls=1"])?
                            }
                            SectionAction::ShiftOpen { .. } => {
                                section_suffix("cashier", None, &[])?
                            }
                            SectionAction::GuestSave { id: None, .. } => {
                                section_suffix("guests", None, &[])?
                            }
                            _ => section_suffix("reservations", None, &[])?,
                        };
                        let (property_id, property_version) =
                            self.property_facts(&suffix)?;
                        (property_id, property_version, None)
                    }
                };
            let command = build_section_command(
                &property_id,
                property_version,
                record_version,
                intent,
            )?;
            let reply = self.post("", &command.to_string(), &intent.key)?;
            data_of(&reply.body)
        })
    }
}

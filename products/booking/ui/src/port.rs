use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::booking::{date_days, valid_property_id};
use erpx_client::wire::{data_envelope, error_fields, escape, text_of, valid_command_key};

pub use erpx_client::wire::booking::valid_origin;
pub use erpx_client::wire::booking::valid_token as valid_link;
use erpx_client::{Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotelImage {
    pub publication_id: String,
    pub alt: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomContent {
    pub type_id: String,
    pub description: String,
    pub beds: String,
    pub size_sqm: Option<i64>,
    pub amenities: String,
    pub images: Vec<HotelImage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hotel {
    pub id: String,
    pub name: String,
    pub description: String,
    pub address: String,
    pub contact_email: String,
    pub contact_phone: String,
    pub currency: String,
    pub check_in: String,
    pub check_out: String,
    pub timezone: String,
    pub images: Vec<HotelImage>,
    pub rooms: Vec<RoomContent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Night {
    pub date: String,
    pub net: i64,
    pub service: i64,
    pub tax: i64,
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuoteLine {
    pub type_id: String,
    pub rate_id: String,
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub child_ages: Vec<i64>,
    pub quantity: i64,
    pub room_name: String,
    pub rate_name: String,
    pub inclusions: String,
    pub total: i64,
    pub due_now: i64,
    pub due_at_hotel: i64,
    pub nights: Vec<Night>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    pub property_id: String,
    pub currency: String,
    pub total: i64,
    pub due_now: i64,
    pub due_at_hotel: i64,
    pub lines: Vec<QuoteLine>,
    pub policy_text: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct QuoteGrant {
    pub token: String,
    pub quote: Quote,
}

impl fmt::Debug for QuoteGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shown = if self.token.is_empty() {
            ""
        } else {
            "***"
        };
        f.debug_struct("QuoteGrant")
            .field("token", &shown)
            .field("quote", &self.quote)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotelRecord {
    pub hotel: Hotel,
    pub offers: Vec<Quote>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryEntry {
    pub slug: String,
    pub id: String,
    pub name: String,
    pub description: String,
    pub address: String,
    pub images: Vec<HotelImage>,
}

pub fn sort_directory(rows: &mut Vec<DirectoryEntry>) {
    rows.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then_with(|| left.slug.cmp(&right.slug))
            .then_with(|| left.id.cmp(&right.id))
    });
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchInput {
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub child_ages: Vec<i64>,
    pub quantity: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guest {
    pub name: String,
    pub email: String,
    pub phone: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomChoice {
    pub type_id: String,
    pub rate_id: String,
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub child_ages: Vec<i64>,
    pub quantity: i64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PaymentStatus {
    pub number: String,
    pub state: String,
    pub payment_state: String,
    pub hotel_id: String,
    pub hotel_name: String,
    pub checkout_url: Option<String>,
    pub management_token: Option<String>,
    pub refund_state: Option<String>,
    pub attempt_token: String,
    pub expires_at: i64,
}

impl fmt::Debug for PaymentStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PaymentStatus")
            .field("number", &self.number)
            .field("state", &self.state)
            .field("payment_state", &self.payment_state)
            .field("hotel_id", &self.hotel_id)
            .field("hotel_name", &self.hotel_name)
            .field("checkout_url", &self.checkout_url)
            .field(
                "management_token",
                &self.management_token.as_ref().map(|_| "***"),
            )
            .field("refund_state", &self.refund_state)
            .field("attempt_token", &"***")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRow {
    pub at: i64,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedRoom {
    pub id: String,
    pub type_id: String,
    pub rate_id: String,
    pub room_name: String,
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub child_ages: Vec<i64>,
    pub state: String,
    pub nights: Vec<Night>,
    pub policy_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManageRate {
    pub id: String,
    pub type_id: String,
    pub name: String,
    pub room_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundRow {
    pub id: String,
    pub amount_minor: i64,
    pub state: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentRow {
    pub id: String,
    pub kind: String,
    pub created_at: i64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PendingChange {
    pub attempt_token: String,
    pub expires_at: i64,
}

impl fmt::Debug for PendingChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingChange")
            .field("attempt_token", &"***")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Change,
    Cancel,
}

impl ChangeKind {
    fn word(self) -> &'static str {
        match self {
            ChangeKind::Change => "change",
            ChangeKind::Cancel => "cancel",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditRoom {
    pub stay_id: String,
    pub room: Option<RoomChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeItem {
    pub stay_id: String,
    pub old_total: i64,
    pub new_total: i64,
    pub fee: i64,
    pub due_at_hotel: i64,
    pub due_now: i64,
    pub refund: i64,
    pub quote: Option<Quote>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ChangeQuote {
    pub token: String,
    pub kind: ChangeKind,
    pub reservation_id: String,
    pub version: i64,
    pub expires_at: i64,
    pub due_now: i64,
    pub refund: i64,
    pub fee: i64,
    pub items: Vec<ChangeItem>,
}

impl fmt::Debug for ChangeQuote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shown = if self.token.is_empty() {
            ""
        } else {
            "***"
        };
        f.debug_struct("ChangeQuote")
            .field("token", &shown)
            .field("kind", &self.kind)
            .field("reservation_id", &self.reservation_id)
            .field("version", &self.version)
            .field("expires_at", &self.expires_at)
            .field("due_now", &self.due_now)
            .field("refund", &self.refund)
            .field("fee", &self.fee)
            .field("items", &self.items)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ChangeReceipt {
    pub id: String,
    pub number: String,
    pub state: String,
    pub checkout_url: Option<String>,
    pub attempt_token: Option<String>,
    pub expires_at: Option<i64>,
}

impl fmt::Debug for ChangeReceipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChangeReceipt")
            .field("id", &self.id)
            .field("number", &self.number)
            .field("state", &self.state)
            .field("checkout_url", &self.checkout_url)
            .field(
                "attempt_token",
                &self.attempt_token.as_ref().map(|_| "***"),
            )
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Purchases {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedBooking {
    pub id: String,
    pub number: String,
    pub state: String,
    pub version: i64,
    pub hotel_id: String,
    pub hotel_name: String,
    pub hotel_address: String,
    pub hotel_email: String,
    pub hotel_phone: String,
    pub guest_name: String,
    pub guest_email: String,
    pub currency: String,
    pub total: i64,
    pub payment_state: String,
    pub history: Vec<HistoryRow>,
    pub rooms: Vec<ManagedRoom>,
    pub purchases: Purchases,
    pub editable_rates: Vec<ManageRate>,
    pub refund_state: Option<String>,
    pub refunds: Vec<RefundRow>,
    pub documents: Vec<DocumentRow>,
    pub due_at_hotel: i64,
    pub pending_change: Option<PendingChange>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentEntry {
    pub date: String,
    pub description: String,
    pub net: i64,
    pub service: i64,
    pub tax: i64,
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestDocument {
    pub number: String,
    pub kind: String,
    pub issued_at: i64,
    pub date: String,
    pub hotel: String,
    pub currency: String,
    pub guest: String,
    pub guest_account: String,
    pub amount: i64,
    pub due_at_issue: i64,
    pub entries: Vec<DocumentEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReserveIn {
    pub property_id: String,
    pub guest: Guest,
    pub notes: String,
    pub quote_token: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Receipt {
    pub id: String,
    pub number: String,
    pub version: i64,
    pub state: String,
    pub hotel_id: String,
    pub hotel_name: String,
    pub guest_name: String,
    pub guest_email: String,
    pub currency: String,
    pub total: i64,
    pub payment_state: String,
    pub management_token: String,
    pub attempt_token: Option<String>,
    pub checkout_url: Option<String>,
    pub expires_at: Option<i64>,
    pub refund_state: Option<String>,
}

impl fmt::Debug for Receipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Receipt")
            .field("id", &self.id)
            .field("number", &self.number)
            .field("version", &self.version)
            .field("state", &self.state)
            .field("hotel_id", &self.hotel_id)
            .field("hotel_name", &self.hotel_name)
            .field("guest_name", &self.guest_name)
            .field("guest_email", &self.guest_email)
            .field("currency", &self.currency)
            .field("total", &self.total)
            .field("payment_state", &self.payment_state)
            .field("management_token", &"***")
            .field(
                "attempt_token",
                &self.attempt_token.as_ref().map(|_| "***"),
            )
            .field("checkout_url", &self.checkout_url)
            .field("expires_at", &self.expires_at)
            .field("refund_state", &self.refund_state)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookingError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Conflict(String),
    QuoteRejected(String),
    ProposalStale(String),
}

impl fmt::Display for BookingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BookingError::Unauthorized => write!(f, "link not valid"),
            BookingError::NotFound => write!(f, "not found"),
            BookingError::Unavailable(message) => write!(f, "unavailable: {message}"),
            BookingError::Invalid(message) => write!(f, "invalid request: {message}"),
            BookingError::Conflict(message) => write!(f, "conflict: {message}"),
            BookingError::QuoteRejected(message) => write!(f, "quote rejected: {message}"),
            BookingError::ProposalStale(message) => write!(f, "proposal stale: {message}"),
        }
    }
}

impl std::error::Error for BookingError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, BookingError>> + Send + 'a>>;

pub const RECOVERY_MESSAGE: &str =
    "If these details match a booking, an access link will be emailed to you";

fn bad() -> BookingError {
    BookingError::Unavailable("invalid booking response".into())
}

fn invalid(message: &str) -> BookingError {
    BookingError::Invalid(message.into())
}

fn valid_document_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128
}

fn valid_slug(slug: &str) -> bool {
    valid_link(slug) && slug != "." && slug != ".."
}

fn host_of(value: &str) -> Option<String> {
    let rest = value
        .split_once("://")
        .map_or(value, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = match authority.rsplit_once(':') {
        Some((host, port))
            if !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            host
        }
        _ => authority,
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

fn scoped_origin(base: &str, slug: &str, origin: &str) -> bool {
    if !valid_origin(origin) {
        return false;
    }
    let rest = origin.strip_prefix("https://").unwrap_or_default();
    let host = rest
        .rsplit_once(':')
        .map_or(rest, |(host, _)| host)
        .to_ascii_lowercase();
    if matches!(host.as_str(), "localhost" | "127.0.0.1") {
        return true;
    }
    let slug = slug.to_ascii_lowercase();
    if host == slug {
        return true;
    }
    let Some(base_host) = host_of(base) else {
        return false;
    };
    if base_host == host {
        return true;
    }
    match base_host.split_once('.') {
        Some((_, parent)) if !parent.is_empty() => host == format!("{slug}.{parent}"),
        _ => false,
    }
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719468;
    let era = if shifted >= 0 { shifted } else { shifted - 146096 } / 146097;
    let day_of_era = shifted - era * 146097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

pub fn plus_days(text: &str, offset: i64) -> Option<String> {
    let (year, month, day) = civil_from_days(date_days(text)?.checked_add(offset)?);
    if !(0..=9999).contains(&year) {
        return None;
    }
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

pub fn validate_search(search: &SearchInput) -> Result<(), BookingError> {
    let arrival =
        date_days(&search.arrival).ok_or_else(|| invalid("Choose a valid check-in date."))?;
    let departure =
        date_days(&search.departure).ok_or_else(|| invalid("Choose a valid check-out date."))?;
    if !(1..=365).contains(&(departure - arrival)) {
        return Err(invalid("Choose a stay between 1 and 365 nights."));
    }
    if !(1..=50).contains(&search.adults) {
        return Err(invalid("Adults per room must be between 1 and 50."));
    }
    if search.child_ages.len() > 20 || search.child_ages.iter().any(|age| !(0..=17).contains(age)) {
        return Err(invalid("Child ages must be whole years from 0 to 17."));
    }
    if !(1..=20).contains(&search.quantity) {
        return Err(invalid("Rooms per selection must be between 1 and 20."));
    }
    Ok(())
}

pub fn default_search(today: &str) -> Option<SearchInput> {
    let search = SearchInput {
        arrival: today.to_owned(),
        departure: plus_days(today, 1)?,
        adults: 2,
        child_ages: Vec::new(),
        quantity: 1,
    };
    validate_search(&search).ok()?;
    Some(search)
}

pub fn valid_checkout_url(url: &str) -> bool {
    if url.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    &rest[..end] == "checkout.stripe.com"
}

fn valid_email(email: &str) -> bool {
    if email.is_empty() || email.chars().count() > 254 {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    if domain.contains('@')
        || !(1..=64).contains(&local.chars().count())
        || local
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
        || domain.is_empty()
        || domain.chars().count() > 253
        || !domain.contains('.')
    {
        return false;
    }
    domain.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    })
}

fn trimmed(text: &str) -> String {
    text.trim().to_owned()
}

pub fn validate_guest(guest: &Guest) -> Result<Guest, BookingError> {
    let guest = Guest {
        name: trimmed(&guest.name),
        email: trimmed(&guest.email),
        phone: trimmed(&guest.phone),
    };
    if guest.name.is_empty() || guest.name.chars().count() > 200 {
        return Err(invalid("Enter the guest full name."));
    }
    if !valid_email(&guest.email) {
        return Err(invalid("Enter a valid guest email."));
    }
    if guest.phone.is_empty() || guest.phone.chars().count() > 80 {
        return Err(invalid("Enter a valid guest phone."));
    }
    Ok(guest)
}

pub fn validate_recover(number: &str, email: &str) -> Result<(String, String), BookingError> {
    let number = trimmed(number);
    if number.is_empty() || number.chars().count() > 100 {
        return Err(invalid("Enter the confirmation number."));
    }
    let email = trimmed(email);
    if email.is_empty() || email.chars().count() > 254 || !email.contains('@') {
        return Err(invalid("Enter the booking email address."));
    }
    Ok((number, email.to_lowercase()))
}

pub fn check_room(room: &RoomChoice) -> Result<(), BookingError> {
    if !valid_property_id(&room.type_id) || !valid_property_id(&room.rate_id) {
        return Err(invalid("Choose a room and rate from the offers."));
    }
    let arrival =
        date_days(&room.arrival).ok_or_else(|| invalid("Choose a valid check-in date."))?;
    let departure =
        date_days(&room.departure).ok_or_else(|| invalid("Choose a valid check-out date."))?;
    if !(1..=365).contains(&(departure - arrival)) {
        return Err(invalid("Choose a stay between 1 and 365 nights."));
    }
    if !(1..=50).contains(&room.adults) {
        return Err(invalid("Adults per room must be between 1 and 50."));
    }
    if room.child_ages.len() > 20
        || room.child_ages.iter().any(|age| !(0..=17).contains(age))
    {
        return Err(invalid("Child ages must be whole years from 0 to 17."));
    }
    if !(1..=200).contains(&room.quantity) {
        return Err(invalid("Rooms per selection must be between 1 and 200."));
    }
    Ok(())
}

fn check_edits(kind: ChangeKind, items: &[EditRoom]) -> Result<(), BookingError> {
    if !(1..=20).contains(&items.len()) {
        return Err(invalid(
            "Choose one available room with current dates and authorized rates.",
        ));
    }
    for (index, item) in items.iter().enumerate() {
        if item.stay_id.is_empty() || item.stay_id.chars().count() > 128 {
            return Err(invalid(
                "Choose one available room with current dates and authorized rates.",
            ));
        }
        if items[..index].iter().any(|seen| seen.stay_id == item.stay_id) {
            return Err(invalid("Choose each room once."));
        }
        match kind {
            ChangeKind::Change => {
                let room = item.room.as_ref().ok_or_else(|| {
                    invalid(
                        "Choose one available room with current dates and authorized rates.",
                    )
                })?;
                check_room(room)?;
                if room.quantity != 1 {
                    return Err(invalid(
                        "Choose one available room with current dates and authorized rates.",
                    ));
                }
            }
            ChangeKind::Cancel => {
                if item.room.is_some() {
                    return Err(invalid(
                        "Choose one available room with current dates and authorized rates.",
                    ));
                }
            }
        }
    }
    Ok(())
}

fn validate_reserve(input: &ReserveIn) -> Result<Guest, BookingError> {
    if !valid_property_id(&input.property_id) {
        return Err(invalid("property id is required"));
    }
    let guest = validate_guest(&input.guest)?;
    if input.notes.trim().chars().count() > 2000 {
        return Err(invalid("Special requests must be 2000 characters or less."));
    }
    if input.quote_token.is_empty()
        || input.quote_token.chars().count() > 100_000
        || input
            .quote_token
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(invalid("Review the original quote and guest details."));
    }
    Ok(guest)
}

pub fn reserve_key(nonce: &str) -> Option<String> {
    uuid_key(nonce)
}

fn valid_uuid_key(key: &str) -> bool {
    key.len() == 36
        && [8, 13, 18, 23]
            .iter()
            .all(|&index| key.as_bytes()[index] == b'-')
        && key
            .bytes()
            .enumerate()
            .all(|(index, byte)| [8, 13, 18, 23].contains(&index) || byte.is_ascii_hexdigit())
}

pub fn uuid_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        "{}-{}-4{}-a{}-{}",
        &nonce[0..8],
        &nonce[8..12],
        &nonce[13..16],
        &nonce[17..20],
        &nonce[20..32]
    ))
}

fn amount_of(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(Value::as_i64)
}

fn nonneg_of(value: &Value, key: &str) -> Option<i64> {
    amount_of(value, key).filter(|amount| *amount >= 0)
}

fn opt_text_of(value: &Value, key: &str) -> Result<Option<String>, BookingError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(bad()),
    }
}

fn refund_ok(state: &str) -> bool {
    matches!(
        state,
        "requested" | "approved" | "processing" | "requires_action" | "succeeded" | "failed"
    )
}

fn refund_state_of(value: &Value, key: &str) -> Result<Option<String>, BookingError> {
    match opt_text_of(value, key)? {
        None => Ok(None),
        Some(state) if refund_ok(&state) => Ok(Some(state)),
        Some(_) => Err(bad()),
    }
}

fn booking_state_ok(state: &str) -> bool {
    matches!(
        state,
        "confirmed" | "payment_pending" | "expired" | "refund_review" | "cancelled" | "completed"
    )
}

fn payment_state_ok(state: &str) -> bool {
    matches!(state, "received" | "pay_at_hotel")
}

fn room_state_ok(state: &str) -> bool {
    matches!(
        state,
        "reserved" | "in_house" | "checked_out" | "cancelled" | "no_show"
    )
}

fn flag_of(value: &Value, key: &str) -> Result<bool, BookingError> {
    value.get(key).and_then(Value::as_bool).ok_or_else(bad)
}

fn images_of(value: &Value) -> Option<Vec<HotelImage>> {
    let mut images = Vec::new();
    for image in value.as_array()? {
        let publication_id = text_of(image, "publicationId")?;
        if publication_id.is_empty() {
            return None;
        }
        images.push(HotelImage {
            publication_id: publication_id.to_owned(),
            alt: text_of(image, "alt").unwrap_or_default().to_owned(),
        });
    }
    Some(images)
}

pub fn hotel_of(value: &Value) -> Option<Hotel> {
    let id = text_of(value, "id")?;
    if id.is_empty() {
        return None;
    }
    let mut rooms = Vec::new();
    for room in value.get("roomContent")?.as_array()? {
        let beds = match room.get("beds") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => text.clone(),
            Some(_) => return None,
        };
        let amenities = match room.get("amenities") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => text.clone(),
            Some(_) => return None,
        };
        let size_sqm = match room.get("sizeSqm") {
            None | Some(Value::Null) => None,
            Some(raw) => Some(
                raw.as_f64()
                    .filter(|size| size.is_finite() && *size > 0.0 && *size <= 10_000.0)
                    .map(|size| size.round() as i64)?,
            ),
        };
        rooms.push(RoomContent {
            type_id: text_of(room, "typeId")?.to_owned(),
            description: text_of(room, "description")?.to_owned(),
            beds,
            size_sqm,
            amenities,
            images: images_of(room.get("images")?)?,
        });
    }
    Some(Hotel {
        id: id.to_owned(),
        name: text_of(value, "name")?.to_owned(),
        description: text_of(value, "description")?.to_owned(),
        address: text_of(value, "address")?.to_owned(),
        contact_email: text_of(value, "contactEmail")?.to_owned(),
        contact_phone: text_of(value, "contactPhone")?.to_owned(),
        currency: text_of(value, "currency")?.to_owned(),
        check_in: text_of(value, "checkIn")?.to_owned(),
        check_out: text_of(value, "checkOut")?.to_owned(),
        timezone: text_of(value, "timezone")?.to_owned(),
        images: images_of(value.get("images")?)?,
        rooms,
    })
}

fn night_of(value: &Value) -> Option<Night> {
    Some(Night {
        date: text_of(value, "date")?.to_owned(),
        net: nonneg_of(value, "net")?,
        service: nonneg_of(value, "service")?,
        tax: nonneg_of(value, "tax")?,
        total: nonneg_of(value, "total")?,
    })
}

fn policy_text_of(value: &Value) -> Result<Option<String>, BookingError> {
    match value.get("policy") {
        None | Some(Value::Null) => Ok(None),
        Some(policy) => Ok(Some(
            text_of(policy, "text").ok_or_else(bad)?.to_owned(),
        )),
    }
}

fn quote_line_of(value: &Value) -> Option<QuoteLine> {
    let mut nights = Vec::new();
    for night in value.get("nights")?.as_array()? {
        nights.push(night_of(night)?);
    }
    let mut child_ages = Vec::new();
    for age in value.get("childAges")?.as_array()? {
        child_ages.push(age.as_i64().filter(|seen| *seen >= 0)?);
    }
    Some(QuoteLine {
        type_id: text_of(value, "typeId")?.to_owned(),
        rate_id: text_of(value, "rateId")?.to_owned(),
        arrival: text_of(value, "arrival")?.to_owned(),
        departure: text_of(value, "departure")?.to_owned(),
        adults: nonneg_of(value, "adults")?,
        child_ages,
        quantity: nonneg_of(value, "quantity")?,
        room_name: text_of(value, "roomName")?.to_owned(),
        rate_name: text_of(value, "rateName")?.to_owned(),
        inclusions: text_of(value, "inclusions")?.to_owned(),
        total: nonneg_of(value, "total")?,
        due_now: nonneg_of(value, "dueNow")?,
        due_at_hotel: nonneg_of(value, "dueAtHotel")?,
        nights,
    })
}

pub fn quote_of(value: &Value) -> Option<Quote> {
    let mut lines = Vec::new();
    for line in value.get("lines")?.as_array()? {
        lines.push(quote_line_of(line)?);
    }
    if lines.is_empty() {
        return None;
    }
    let policy_text = match value.get("policy") {
        None | Some(Value::Null) => None,
        Some(policy) => Some(text_of(policy, "text")?.to_owned()),
    };
    Some(Quote {
        property_id: text_of(value, "propertyId")?.to_owned(),
        currency: text_of(value, "currency")?.to_owned(),
        total: nonneg_of(value, "total")?,
        due_now: nonneg_of(value, "dueNow")?,
        due_at_hotel: nonneg_of(value, "dueAtHotel")?,
        lines,
        policy_text,
    })
}

fn hotel_record_row(row: &Value) -> Result<HotelRecord, BookingError> {
    let hotel = hotel_of(row.get("hotel").ok_or_else(bad)?).ok_or_else(bad)?;
    let mut offers = Vec::new();
    for offer in row
        .get("offers")
        .ok_or_else(bad)?
        .as_array()
        .ok_or_else(bad)?
    {
        let quote = quote_of(offer).ok_or_else(bad)?;
        if quote.property_id != hotel.id {
            return Err(bad());
        }
        offers.push(quote);
    }
    Ok(HotelRecord { hotel, offers })
}

fn hotel_records_of(data: &Value) -> Result<Vec<HotelRecord>, BookingError> {
    let rows = data.as_array().ok_or_else(bad)?;
    let mut records = Vec::new();
    for row in rows {
        let record = hotel_record_row(row)?;
        if records.iter().any(|seen: &HotelRecord| seen.hotel.id == record.hotel.id) {
            return Err(bad());
        }
        records.push(record);
    }
    Ok(records)
}

fn hotel_record_of(data: &Value, property_id: &str) -> Result<Option<HotelRecord>, BookingError> {
    let mut records = hotel_records_of(data)?;
    match records.len() {
        0 => Ok(None),
        1 => {
            let record = records.remove(0);
            if record.hotel.id != property_id {
                return Err(bad());
            }
            Ok(Some(record))
        }
        _ => Err(bad()),
    }
}

fn payment_of(
    data: &Value,
    attempt: &str,
    property_id: Option<&str>,
) -> Result<Option<PaymentStatus>, BookingError> {
    let hotel = data.get("hotel").ok_or_else(bad)?;
    let hotel_id = text_of(hotel, "id").ok_or_else(bad)?;
    if hotel_id.is_empty() {
        return Err(bad());
    }
    if property_id.is_some_and(|want| want != hotel_id) {
        return Ok(None);
    }
    let attempt_token = text_of(data, "attemptToken").ok_or_else(bad)?;
    if attempt_token != attempt {
        return Err(bad());
    }
    let checkout_url = opt_text_of(data, "checkoutUrl")?;
    if checkout_url
        .as_deref()
        .is_some_and(|url| !valid_checkout_url(url))
    {
        return Err(bad());
    }
    let number = text_of(data, "number")
        .filter(|text| !text.is_empty())
        .ok_or_else(bad)?;
    let state = text_of(data, "state").ok_or_else(bad)?;
    if !booking_state_ok(state) {
        return Err(bad());
    }
    let payment_state = text_of(data, "paymentState").ok_or_else(bad)?;
    if !payment_state_ok(payment_state) {
        return Err(bad());
    }
    Ok(Some(PaymentStatus {
        number: number.to_owned(),
        state: state.to_owned(),
        payment_state: payment_state.to_owned(),
        hotel_id: hotel_id.to_owned(),
        hotel_name: text_of(hotel, "name").ok_or_else(bad)?.to_owned(),
        checkout_url,
        management_token: opt_text_of(data, "managementToken")?,
        refund_state: refund_state_of(data, "refundState")?,
        attempt_token: attempt_token.to_owned(),
        expires_at: amount_of(data, "expiresAt")
            .filter(|value| *value > 0)
            .ok_or_else(bad)?,
    }))
}

fn managed_of(data: &Value) -> Result<ManagedBooking, BookingError> {
    let hotel = data.get("hotel").ok_or_else(bad)?;
    let guest = data.get("guest").ok_or_else(bad)?;
    let purchases = data.get("purchases").ok_or_else(bad)?;
    let mut rooms = Vec::new();
    for room in data
        .get("rooms")
        .ok_or_else(bad)?
        .as_array()
        .ok_or_else(bad)?
    {
        let mut child_ages = Vec::new();
        for age in room
            .get("childAges")
            .ok_or_else(bad)?
            .as_array()
            .ok_or_else(bad)?
        {
            child_ages.push(
                age.as_i64()
                    .filter(|seen| *seen >= 0)
                    .ok_or_else(bad)?,
            );
        }
        let mut nights = Vec::new();
        for night in room
            .get("nights")
            .ok_or_else(bad)?
            .as_array()
            .ok_or_else(bad)?
        {
            nights.push(night_of(night).ok_or_else(bad)?);
        }
        let room_state = text_of(room, "state").ok_or_else(bad)?;
        if !room_state_ok(room_state) {
            return Err(bad());
        }
        rooms.push(ManagedRoom {
            id: text_of(room, "id").ok_or_else(bad)?.to_owned(),
            type_id: text_of(room, "typeId").ok_or_else(bad)?.to_owned(),
            rate_id: text_of(room, "rateId").ok_or_else(bad)?.to_owned(),
            room_name: text_of(room, "roomName").ok_or_else(bad)?.to_owned(),
            arrival: text_of(room, "arrival").ok_or_else(bad)?.to_owned(),
            departure: text_of(room, "departure").ok_or_else(bad)?.to_owned(),
            adults: nonneg_of(room, "adults").ok_or_else(bad)?,
            child_ages,
            state: room_state.to_owned(),
            nights,
            policy_text: policy_text_of(room)?,
        });
    }
    let mut editable_rates = Vec::new();
    for rate in data
        .get("editableRates")
        .ok_or_else(bad)?
        .as_array()
        .ok_or_else(bad)?
    {
        editable_rates.push(ManageRate {
            id: text_of(rate, "id").ok_or_else(bad)?.to_owned(),
            type_id: text_of(rate, "typeId").ok_or_else(bad)?.to_owned(),
            name: text_of(rate, "name").ok_or_else(bad)?.to_owned(),
            room_name: text_of(rate, "roomName").ok_or_else(bad)?.to_owned(),
        });
    }
    let mut refunds = Vec::new();
    for refund in data
        .get("refunds")
        .ok_or_else(bad)?
        .as_array()
        .ok_or_else(bad)?
    {
        let refund_state_row = text_of(refund, "state").ok_or_else(bad)?;
        if !refund_ok(refund_state_row) {
            return Err(bad());
        }
        refunds.push(RefundRow {
            id: text_of(refund, "id")
                .filter(|text| !text.is_empty())
                .ok_or_else(bad)?
                .to_owned(),
            amount_minor: nonneg_of(refund, "amount_minor").ok_or_else(bad)?,
            state: refund_state_row.to_owned(),
            reason: text_of(refund, "reason").ok_or_else(bad)?.to_owned(),
        });
    }
    let mut documents = Vec::new();
    for document in data
        .get("documents")
        .ok_or_else(bad)?
        .as_array()
        .ok_or_else(bad)?
    {
        documents.push(DocumentRow {
            id: text_of(document, "id").ok_or_else(bad)?.to_owned(),
            kind: text_of(document, "kind").ok_or_else(bad)?.to_owned(),
            created_at: amount_of(document, "created_at").ok_or_else(bad)?,
        });
    }
    let pending_change = match data.get("pendingChange") {
        None | Some(Value::Null) => None,
        Some(change) => Some(PendingChange {
            attempt_token: text_of(change, "attemptToken")
                .filter(|text| !text.is_empty())
                .ok_or_else(bad)?
                .to_owned(),
            expires_at: amount_of(change, "expiresAt")
                .filter(|value| *value > 0)
                .ok_or_else(bad)?,
        }),
    };
    let mut history = Vec::new();
    for row in data
        .get("history")
        .ok_or_else(bad)?
        .as_array()
        .ok_or_else(bad)?
    {
        history.push(HistoryRow {
            at: amount_of(row, "at").ok_or_else(bad)?,
            action: text_of(row, "action")
                .filter(|text| !text.is_empty())
                .ok_or_else(bad)?
                .to_owned(),
        });
    }
    let number = text_of(data, "number")
        .filter(|text| !text.is_empty())
        .ok_or_else(bad)?;
    let state = text_of(data, "state").ok_or_else(bad)?;
    if !booking_state_ok(state) {
        return Err(bad());
    }
    let version = amount_of(data, "version")
        .filter(|value| *value >= 1)
        .ok_or_else(bad)?;
    let payment_state = text_of(data, "paymentState").ok_or_else(bad)?;
    if !payment_state_ok(payment_state) {
        return Err(bad());
    }
    Ok(ManagedBooking {
        id: text_of(data, "id")
            .filter(|text| !text.is_empty())
            .ok_or_else(bad)?
            .to_owned(),
        number: number.to_owned(),
        state: state.to_owned(),
        version,
        hotel_id: text_of(hotel, "id").ok_or_else(bad)?.to_owned(),
        hotel_name: text_of(hotel, "name").ok_or_else(bad)?.to_owned(),
        hotel_address: text_of(hotel, "address").ok_or_else(bad)?.to_owned(),
        hotel_email: text_of(hotel, "contactEmail").ok_or_else(bad)?.to_owned(),
        hotel_phone: text_of(hotel, "contactPhone").ok_or_else(bad)?.to_owned(),
        history,
        guest_name: text_of(guest, "name").ok_or_else(bad)?.to_owned(),
        guest_email: text_of(guest, "email").ok_or_else(bad)?.to_owned(),
        currency: text_of(data, "currency").ok_or_else(bad)?.to_owned(),
        total: nonneg_of(data, "total").ok_or_else(bad)?,
        payment_state: payment_state.to_owned(),
        rooms,
        purchases: Purchases {
            new_work: flag_of(purchases, "newWork")?,
            settle_existing: flag_of(purchases, "settleExisting")?,
            history: flag_of(purchases, "history")?,
        },
        editable_rates,
        refund_state: refund_state_of(data, "refundState")?,
        refunds,
        documents,
        due_at_hotel: nonneg_of(data, "dueAtHotel").ok_or_else(bad)?,
        pending_change,
    })
}

fn document_of(data: &Value) -> Result<GuestDocument, BookingError> {
    let mut entries = Vec::new();
    for entry in data
        .get("entries")
        .ok_or_else(bad)?
        .as_array()
        .ok_or_else(bad)?
    {
        entries.push(DocumentEntry {
            date: text_of(entry, "date").ok_or_else(bad)?.to_owned(),
            description: text_of(entry, "description").ok_or_else(bad)?.to_owned(),
            net: amount_of(entry, "net").ok_or_else(bad)?,
            service: amount_of(entry, "service").ok_or_else(bad)?,
            tax: amount_of(entry, "tax").ok_or_else(bad)?,
            total: amount_of(entry, "total").ok_or_else(bad)?,
        });
    }
    Ok(GuestDocument {
        number: text_of(data, "number").ok_or_else(bad)?.to_owned(),
        kind: text_of(data, "kind").ok_or_else(bad)?.to_owned(),
        issued_at: amount_of(data, "issuedAt").ok_or_else(bad)?,
        date: text_of(data, "date").ok_or_else(bad)?.to_owned(),
        hotel: text_of(data, "hotel").ok_or_else(bad)?.to_owned(),
        currency: text_of(data, "currency").ok_or_else(bad)?.to_owned(),
        guest: text_of(data, "guest").ok_or_else(bad)?.to_owned(),
        guest_account: text_of(data, "guestAccount").ok_or_else(bad)?.to_owned(),
        amount: amount_of(data, "amount").ok_or_else(bad)?,
        due_at_issue: amount_of(data, "dueAtIssue").ok_or_else(bad)?,
        entries,
    })
}

fn quote_grant_of(
    data: &Value,
    property_id: &str,
    rooms: &[RoomChoice],
) -> Result<QuoteGrant, BookingError> {
    let token = text_of(data, "token")
        .filter(|token| !token.is_empty())
        .ok_or_else(bad)?;
    let quote = quote_of(data.get("quote").ok_or_else(bad)?).ok_or_else(bad)?;
    if quote.property_id != property_id
        || quote.lines.len() != rooms.len()
        || quote.lines.iter().zip(rooms).any(|(line, room)| {
            line.type_id != room.type_id
                || line.rate_id != room.rate_id
                || line.arrival != room.arrival
                || line.departure != room.departure
                || line.adults != room.adults
                || line.child_ages != room.child_ages
                || line.quantity != room.quantity
        })
    {
        return Err(bad());
    }
    Ok(QuoteGrant {
        token: token.to_owned(),
        quote,
    })
}

fn receipt_of(
    data: &Value,
    property_id: &str,
    guest: &Guest,
) -> Result<Receipt, BookingError> {
    let hotel = data.get("hotel").ok_or_else(bad)?;
    let receipt_guest = data.get("guest").ok_or_else(bad)?;
    let _hotel_address = text_of(hotel, "address").ok_or_else(bad)?;
    let _hotel_email = text_of(hotel, "contactEmail").ok_or_else(bad)?;
    let _hotel_phone = text_of(hotel, "contactPhone").ok_or_else(bad)?;
    if text_of(hotel, "id").ok_or_else(bad)? != property_id
        || text_of(receipt_guest, "name").ok_or_else(bad)? != guest.name
        || text_of(receipt_guest, "email").ok_or_else(bad)? != guest.email
    {
        return Err(bad());
    }
    let id = text_of(data, "id")
        .filter(|text| !text.is_empty())
        .ok_or_else(bad)?;
    let number = text_of(data, "number")
        .filter(|text| !text.is_empty())
        .ok_or_else(bad)?;
    let version = amount_of(data, "version").filter(|value| *value >= 1).ok_or_else(bad)?;
    let state = text_of(data, "state").ok_or_else(bad)?;
    if !booking_state_ok(state) {
        return Err(bad());
    }
    let currency = text_of(data, "currency").ok_or_else(bad)?;
    if currency != "THB" {
        return Err(bad());
    }
    let total = amount_of(data, "total").filter(|value| *value >= 0).ok_or_else(bad)?;
    let payment_state = text_of(data, "paymentState").ok_or_else(bad)?;
    if !payment_state_ok(payment_state) {
        return Err(bad());
    }
    let management_token = text_of(data, "managementToken")
        .filter(|text| !text.is_empty())
        .ok_or_else(bad)?;
    let checkout_url = opt_text_of(data, "checkoutUrl")?;
    if checkout_url
        .as_deref()
        .is_some_and(|url| !valid_checkout_url(url))
    {
        return Err(bad());
    }
    let (attempt_token, expires_at) = match data.get("attemptToken") {
        None | Some(Value::Null) => (None, None),
        Some(Value::String(token)) if !token.is_empty() => {
            let expires = amount_of(data, "expiresAt")
                .filter(|value| *value > 0)
                .ok_or_else(bad)?;
            (Some(token.clone()), Some(expires))
        }
        _ => return Err(bad()),
    };
    if state == "payment_pending" && (attempt_token.is_none() || checkout_url.is_none()) {
        return Err(bad());
    }
    Ok(Receipt {
        id: id.to_owned(),
        number: number.to_owned(),
        version,
        state: state.to_owned(),
        hotel_id: property_id.to_owned(),
        hotel_name: text_of(hotel, "name").ok_or_else(bad)?.to_owned(),
        guest_name: guest.name.clone(),
        guest_email: guest.email.clone(),
        currency: currency.to_owned(),
        total,
        payment_state: payment_state.to_owned(),
        management_token: management_token.to_owned(),
        attempt_token,
        checkout_url,
        expires_at,
        refund_state: refund_state_of(data, "refundState")?,
    })
}

fn change_quote_of(
    data: &Value,
    kind: ChangeKind,
    items: &[EditRoom],
) -> Result<ChangeQuote, BookingError> {
    let token = text_of(data, "token")
        .filter(|token| !token.is_empty())
        .ok_or_else(bad)?.to_owned();
    let proposal = data.get("proposal").ok_or_else(bad)?;
    if text_of(proposal, "kind").ok_or_else(bad)? != kind.word() {
        return Err(bad());
    }
    let reservation_id = text_of(proposal, "reservationId")
        .filter(|text| !text.is_empty())
        .ok_or_else(bad)?.to_owned();
    let version = amount_of(proposal, "version")
        .filter(|value| *value >= 1)
        .ok_or_else(bad)?;
    let expires_at = amount_of(proposal, "expiresAt")
        .filter(|value| *value > 0)
        .ok_or_else(bad)?;
    let due_now = nonneg_of(proposal, "dueNow").ok_or_else(bad)?;
    let refund = nonneg_of(proposal, "refund").ok_or_else(bad)?;
    let fee = nonneg_of(proposal, "fee").ok_or_else(bad)?;
    let rows = proposal
        .get("items")
        .ok_or_else(bad)?
        .as_array()
        .ok_or_else(bad)?;
    if rows.is_empty() || rows.len() != items.len() {
        return Err(bad());
    }
    let mut parsed = Vec::new();
    let mut quote_property: Option<String> = None;
    let mut sum_now: i64 = 0;
    let mut sum_refund: i64 = 0;
    let mut sum_fee: i64 = 0;
    for row in rows {
        let stay_id = text_of(row, "stayId")
            .filter(|text| !text.is_empty())
            .ok_or_else(bad)?.to_owned();
        let requested = items
            .iter()
            .find(|seen| seen.stay_id == stay_id)
            .ok_or_else(bad)?;
        if parsed.iter().any(|seen: &ChangeItem| seen.stay_id == stay_id) {
            return Err(bad());
        }
        let quote = match (kind, row.get("quote")) {
            (ChangeKind::Change, Some(value)) => Some(quote_of(value).ok_or_else(bad)?),
            (ChangeKind::Cancel, None | Some(Value::Null)) => None,
            _ => return Err(bad()),
        };
        if let Some(quoted) = &quote {
            let room = requested.room.as_ref().ok_or_else(bad)?;
            if quoted.lines.len() != 1
                || quoted.lines.iter().any(|line| {
                    line.type_id != room.type_id
                        || line.rate_id != room.rate_id
                        || line.arrival != room.arrival
                        || line.departure != room.departure
                        || line.adults != room.adults
                        || line.child_ages != room.child_ages
                        || line.quantity != room.quantity
                })
            {
                return Err(bad());
            }
            match &quote_property {
                None => quote_property = Some(quoted.property_id.clone()),
                Some(seen) if seen != &quoted.property_id => return Err(bad()),
                _ => {}
            }
        }
        let item = ChangeItem {
            stay_id,
            old_total: nonneg_of(row, "oldTotal").ok_or_else(bad)?,
            new_total: nonneg_of(row, "newTotal").ok_or_else(bad)?,
            fee: nonneg_of(row, "fee").ok_or_else(bad)?,
            due_at_hotel: nonneg_of(row, "dueAtHotel").ok_or_else(bad)?,
            due_now: nonneg_of(row, "dueNow").ok_or_else(bad)?,
            refund: nonneg_of(row, "refund").ok_or_else(bad)?,
            quote,
        };
        if item
            .quote
            .as_ref()
            .is_some_and(|quoted| quoted.total != item.new_total)
        {
            return Err(bad());
        }
        sum_now = sum_now.checked_add(item.due_now).ok_or_else(bad)?;
        sum_refund = sum_refund.checked_add(item.refund).ok_or_else(bad)?;
        sum_fee = sum_fee.checked_add(item.fee).ok_or_else(bad)?;
        parsed.push(item);
    }
    if sum_now != due_now || sum_refund != refund || sum_fee != fee {
        return Err(bad());
    }
    Ok(ChangeQuote {
        token,
        kind,
        reservation_id,
        version,
        expires_at,
        due_now,
        refund,
        fee,
        items: parsed,
    })
}

fn change_receipt_of(
    data: &Value,
    kind: ChangeKind,
    whole_cancel: bool,
    booking_id: &str,
    booking_number: &str,
) -> Result<ChangeReceipt, BookingError> {
    if text_of(data, "id").ok_or_else(bad)? != booking_id
        || text_of(data, "number").ok_or_else(bad)? != booking_number
    {
        return Err(bad());
    }
    let state = text_of(data, "state")
        .filter(|text| !text.is_empty() && booking_state_ok(text))
        .ok_or_else(bad)?.to_owned();
    let applied = match kind {
        ChangeKind::Change => matches!(state.as_str(), "confirmed" | "payment_pending"),
        ChangeKind::Cancel if whole_cancel => {
            matches!(state.as_str(), "cancelled" | "completed" | "payment_pending")
        }
        ChangeKind::Cancel => {
            matches!(
                state.as_str(),
                "confirmed" | "cancelled" | "completed" | "payment_pending"
            )
        }
    };
    if !applied {
        return Err(bad());
    }
    let checkout_url = opt_text_of(data, "checkoutUrl")?;
    if checkout_url
        .as_deref()
        .is_some_and(|url| !valid_checkout_url(url))
    {
        return Err(bad());
    }
    let attempt_token = match opt_text_of(data, "attemptToken")? {
        Some(token) if token.is_empty() => return Err(bad()),
        other => other,
    };
    let expires_at = match data.get("expiresAt") {
        None | Some(Value::Null) => None,
        Some(Value::Number(_)) => Some(
            amount_of(data, "expiresAt")
                .filter(|value| *value > 0)
                .ok_or_else(bad)?,
        ),
        Some(_) => return Err(bad()),
    };
    if attempt_token.is_some() != expires_at.is_some() {
        return Err(bad());
    }
    if state == "payment_pending" && (attempt_token.is_none() || checkout_url.is_none()) {
        return Err(bad());
    }
    Ok(ChangeReceipt {
        id: booking_id.to_owned(),
        number: booking_number.to_owned(),
        state,
        checkout_url,
        attempt_token,
        expires_at,
    })
}

pub trait BookingPort: Send + Sync {
    fn catalog<'a>(&'a self) -> Fut<'a, Vec<Hotel>>;
    fn directory<'a>(&'a self) -> Fut<'a, Vec<DirectoryEntry>> {
        let _ = self;
        Box::pin(async move {
            Err(BookingError::Unavailable(
                "booking directory unavailable".to_owned(),
            ))
        })
    }
    fn get_hotel<'a>(
        &'a self,
        search: &'a SearchInput,
        property_id: &'a str,
    ) -> Fut<'a, Option<HotelRecord>>;
    fn offers<'a>(&'a self, search: &'a SearchInput) -> Fut<'a, Vec<HotelRecord>> {
        let _ = search;
        Box::pin(async move {
            Err(BookingError::Unavailable(
                "booking offers unavailable".to_owned(),
            ))
        })
    }
    fn payment_status<'a>(
        &'a self,
        attempt: &'a str,
        property_id: Option<&'a str>,
    ) -> Fut<'a, Option<PaymentStatus>>;
    fn manage<'a>(&'a self, token: &'a str) -> Fut<'a, ManagedBooking>;
    fn document<'a>(
        &'a self,
        token: &'a str,
        document_id: &'a str,
    ) -> Fut<'a, Option<GuestDocument>>;
    fn recover<'a>(&'a self, number: &'a str, email: &'a str) -> Fut<'a, String>;
    fn quote<'a>(
        &'a self,
        property_id: &'a str,
        rooms: &'a [RoomChoice],
    ) -> Fut<'a, QuoteGrant>;
    fn reserve<'a>(&'a self, input: &'a ReserveIn, key: &'a str) -> Fut<'a, Receipt>;
    fn change_quote<'a>(
        &'a self,
        token: &'a str,
        kind: ChangeKind,
        items: &'a [EditRoom],
    ) -> Fut<'a, ChangeQuote>;
    fn change_confirm<'a>(
        &'a self,
        token: &'a str,
        kind: ChangeKind,
        proposal_token: &'a str,
        version: i64,
        key: &'a str,
        booking_id: &'a str,
        booking_number: &'a str,
    ) -> Fut<'a, ChangeReceipt>;
    fn cancel_booking<'a>(
        &'a self,
        token: &'a str,
        key: &'a str,
        version: i64,
        booking_id: &'a str,
        booking_number: &'a str,
    ) -> Fut<'a, ChangeReceipt>;
}

const BLOCKED_HEADERS: [&str; 28] = [
    "cookie",
    "authorization",
    "origin",
    "content-type",
    "idempotency-key",
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-branch",
    "x-erpx-context-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-requested-company",
    "x-erpx-context-user",
    "x-erpx-context-permissions",
    "x-erpx-context-branch-id",
    "x-erpx-context-department-id",
    "x-erpx-context-actor",
    "x-erpx-context-holding",
    "x-erpx-context-session",
    "x-erpx-context-expires-at",
    "x-erpx-context-modules",
];

fn map_status(status: u16, body: &str) -> BookingError {
    let (code, message) = error_fields(body);
    let text = message.unwrap_or_default();
    if status == 409
        && matches!(
            code.as_deref(),
            Some("PMS_QUOTE_EXPIRED" | "PMS_QUOTE_CHANGED")
        )
    {
        return BookingError::QuoteRejected(if text.is_empty() {
            code.unwrap_or_else(|| format!("http {status}"))
        } else {
            text
        });
    }
    if status == 422 && code.as_deref() == Some("PMS_QUOTE_INVALID") {
        return BookingError::QuoteRejected(if text.is_empty() {
            code.unwrap_or_else(|| format!("http {status}"))
        } else {
            text
        });
    }
    if status == 409 && code.as_deref() == Some("PMS_PROPOSAL_STALE") {
        return BookingError::ProposalStale(if text.is_empty() {
            code.unwrap_or_else(|| format!("http {status}"))
        } else {
            text
        });
    }
    match status {
        401 | 403 => BookingError::Unauthorized,
        404 => BookingError::NotFound,
        409 => BookingError::Conflict(if text.is_empty() {
            code.unwrap_or_else(|| format!("http {status}"))
        } else {
            text
        }),
        400 | 422 => BookingError::Invalid(if text.is_empty() {
            code.unwrap_or_else(|| format!("http {status}"))
        } else {
            text
        }),
        _ if (500..600).contains(&status) => BookingError::Unavailable(if text.is_empty() {
            format!("booking request failed with status {status}")
        } else {
            text
        }),
        _ => BookingError::Unavailable(if text.is_empty() {
            format!("booking request failed with status {status}")
        } else {
            text
        }),
    }
}

fn data_of(body: &str) -> Result<Value, BookingError> {
    data_envelope(body).map_err(BookingError::Unavailable)
}

pub struct HttpBookingPort<T: Transport> {
    base: String,
    slug: String,
    origin: String,
    headers: Vec<(String, String)>,
    transport: T,
    directory_slugs: Option<Vec<String>>,
}

impl<T: Transport> HttpBookingPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        origin: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Result<Self, BookingError> {
        let base = base_url.into().trim_end_matches('/').to_owned();
        let slug = holding_slug.into();
        let origin = origin.into();
        if base.is_empty() {
            return Err(invalid("booking base URL is required"));
        }
        if !valid_slug(&slug) {
            return Err(invalid("holding slug is required"));
        }
        if !scoped_origin(&base, &slug, &origin) {
            return Err(invalid("booking origin is required"));
        }
        Ok(Self {
            base,
            slug,
            origin,
            headers,
            transport,
            directory_slugs: None,
        })
    }

    pub fn with_directory_slugs(mut self, slugs: Vec<String>) -> Self {
        let mut unique = Vec::new();
        for slug in slugs {
            if !unique.contains(&slug) {
                unique.push(slug);
            }
        }
        self.directory_slugs = Some(unique);
        self
    }

    fn url(&self, action: &str) -> String {
        self.url_for(&self.slug, action)
    }

    fn url_for(&self, slug: &str, action: &str) -> String {
        erpx_client::wire::booking::url(&self.base, slug, action)
    }

    fn public_headers(&self) -> Vec<(String, String)> {
        erpx_client::wire::public_headers(&self.headers, &BLOCKED_HEADERS)
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, BookingError> {
        let reply = self
            .transport
            .get(&self.url(suffix), &self.public_headers())
            .map_err(BookingError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, BookingError> {
        let reply = self
            .transport
            .get(&self.url(suffix), &self.public_headers())
            .map_err(BookingError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(Some(reply));
        }
        if reply.status == 404
            && error_fields(&reply.body)
                .0
                .as_deref()
                .is_some_and(|code| not_found_codes.contains(&code))
        {
            return Ok(None);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post(
        &self,
        action: &str,
        body: &str,
        token: Option<&str>,
        key: Option<&str>,
        not_found_code: Option<&str>,
    ) -> Result<Option<TransportResponse>, BookingError> {
        let mut headers = self.public_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("origin".to_owned(), self.origin.clone()));
        if let Some(key) = key {
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
        }
        if let Some(token) = token {
            headers.push(("authorization".to_owned(), format!("Bearer {token}")));
        }
        let reply = self
            .transport
            .post(&self.url(action), &headers, body)
            .map_err(BookingError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(Some(reply));
        }
        if reply.status == 404
            && not_found_code
                .is_some_and(|code| error_fields(&reply.body).0.as_deref() == Some(code))
        {
            return Ok(None);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> BookingPort for HttpBookingPort<T> {
    fn catalog<'a>(&'a self) -> Fut<'a, Vec<Hotel>> {
        Box::pin(async move {
            let reply = self.get("catalog")?;
            let data = data_of(&reply.body)?;
            let mut hotels = Vec::new();
            for row in data.as_array().ok_or_else(bad)? {
                hotels.push(hotel_of(row).ok_or_else(bad)?);
            }
            Ok(hotels)
        })
    }

    fn directory<'a>(&'a self) -> Fut<'a, Vec<DirectoryEntry>> {
        Box::pin(async move {
            let slugs: Vec<String> = self
                .directory_slugs
                .clone()
                .unwrap_or_else(|| vec![self.slug.clone()]);
            if slugs.iter().any(|slug| !valid_slug(slug)) {
                return Err(invalid("holding slug is required"));
            }
            let mut rows = Vec::new();
            for slug in &slugs {
                let reply = self
                    .transport
                    .get(&self.url_for(slug, "catalog"), &self.public_headers())
                    .map_err(BookingError::Unavailable)?;
                if !(200..300).contains(&reply.status) {
                    if error_fields(&reply.body).0.as_deref() == Some("BOOKING_COMING_SOON") {
                        continue;
                    }
                    return Err(map_status(reply.status, &reply.body));
                }
                let data = data_of(&reply.body)?;
                for row in data.as_array().ok_or_else(bad)? {
                    let hotel = hotel_of(row).ok_or_else(bad)?;
                    if rows
                        .iter()
                        .any(|seen: &DirectoryEntry| seen.slug == *slug && seen.id == hotel.id)
                    {
                        return Err(bad());
                    }
                    rows.push(DirectoryEntry {
                        slug: slug.clone(),
                        id: hotel.id,
                        name: hotel.name,
                        description: hotel.description,
                        address: hotel.address,
                        images: hotel.images,
                    });
                }
            }
            sort_directory(&mut rows);
            Ok(rows)
        })
    }

    fn get_hotel<'a>(
        &'a self,
        search: &'a SearchInput,
        property_id: &'a str,
    ) -> Fut<'a, Option<HotelRecord>> {
        Box::pin(async move {
            validate_search(search)?;
            if !valid_property_id(property_id) {
                return Err(invalid("property id is required"));
            }
            let body = serde_json::json!({
                "search": {
                    "arrival": search.arrival,
                    "departure": search.departure,
                    "adults": search.adults,
                    "childAges": search.child_ages,
                    "quantity": search.quantity
                },
                "propertyId": property_id
            });
            let reply = self
                .post("availability", &body.to_string(), None, None, None)?
                .ok_or_else(bad)?;
            hotel_record_of(&data_of(&reply.body)?, property_id)
        })
    }

    fn offers<'a>(&'a self, search: &'a SearchInput) -> Fut<'a, Vec<HotelRecord>> {
        Box::pin(async move {
            validate_search(search)?;
            let body = serde_json::json!({
                "search": {
                    "arrival": search.arrival,
                    "departure": search.departure,
                    "adults": search.adults,
                    "childAges": search.child_ages,
                    "quantity": search.quantity
                }
            });
            let reply = self
                .post("availability", &body.to_string(), None, None, None)?
                .ok_or_else(bad)?;
            hotel_records_of(&data_of(&reply.body)?)
        })
    }

    fn payment_status<'a>(
        &'a self,
        attempt: &'a str,
        property_id: Option<&'a str>,
    ) -> Fut<'a, Option<PaymentStatus>> {
        Box::pin(async move {
            if !valid_link(attempt) {
                return Err(invalid("invalid booking payment link"));
            }
            if let Some(property_id) = property_id {
                if !valid_property_id(property_id) {
                    return Err(invalid("property id is required"));
                }
            }
            let suffix = format!("reservations?attempt={}", escape(attempt));
            let Some(reply) =
                self.get_opt(&suffix, &["PMS_PAYMENT_NOT_FOUND", "BOOKING_COMING_SOON"])?
            else {
                return Ok(None);
            };
            payment_of(&data_of(&reply.body)?, attempt, property_id)
        })
    }

    fn manage<'a>(&'a self, token: &'a str) -> Fut<'a, ManagedBooking> {
        Box::pin(async move {
            if !valid_link(token) {
                return Err(invalid("Enter the private booking link token."));
            }
            let reply = self
                .post("manage", "{}", Some(token), None, None)?
                .ok_or_else(bad)?;
            managed_of(&data_of(&reply.body)?)
        })
    }

    fn document<'a>(
        &'a self,
        token: &'a str,
        document_id: &'a str,
    ) -> Fut<'a, Option<GuestDocument>> {
        Box::pin(async move {
            if !valid_link(token) {
                return Err(invalid("Enter the private booking link token."));
            }
            if !valid_document_id(document_id) {
                return Err(invalid("a valid document id is required"));
            }
            let body = serde_json::json!({ "id": document_id });
            let Some(reply) = self.post(
                "document",
                &body.to_string(),
                Some(token),
                None,
                Some("PMS_DOCUMENT_NOT_FOUND"),
            )?
            else {
                return Ok(None);
            };
            Ok(Some(document_of(&data_of(&reply.body)?)?))
        })
    }

    fn recover<'a>(&'a self, number: &'a str, email: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            let (number, email) = validate_recover(number, email)?;
            let body = serde_json::json!({ "number": number, "email": email });
            let reply = self
                .post("recover", &body.to_string(), None, None, None)?
                .ok_or_else(bad)?;
            let data = data_of(&reply.body)?;
            let message = text_of(&data, "message").ok_or_else(bad)?;
            if message != RECOVERY_MESSAGE {
                return Err(bad());
            }
            Ok(message.to_owned())
        })
    }

    fn quote<'a>(
        &'a self,
        property_id: &'a str,
        rooms: &'a [RoomChoice],
    ) -> Fut<'a, QuoteGrant> {
        Box::pin(async move {
            if !valid_property_id(property_id) {
                return Err(invalid("property id is required"));
            }
            if !(1..=10).contains(&rooms.len()) {
                return Err(invalid("Choose between 1 and 10 room selections."));
            }
            for room in rooms {
                check_room(room)?;
            }
            if rooms.iter().map(|room| room.quantity).sum::<i64>() > 20 {
                return Err(invalid(
                    "Book at most 20 rooms online; contact the hotel for groups.",
                ));
            }
            let body = serde_json::json!({
                "propertyId": property_id,
                "rooms": rooms.iter().map(|room| serde_json::json!({
                    "typeId": room.type_id,
                    "rateId": room.rate_id,
                    "arrival": room.arrival,
                    "departure": room.departure,
                    "adults": room.adults,
                    "childAges": room.child_ages,
                    "quantity": room.quantity
                })).collect::<Vec<_>>()
            });
            let reply = self
                .post("quote", &body.to_string(), None, None, None)?
                .ok_or_else(bad)?;
            quote_grant_of(&data_of(&reply.body)?, property_id, rooms)
        })
    }

    fn reserve<'a>(&'a self, input: &'a ReserveIn, key: &'a str) -> Fut<'a, Receipt> {
        Box::pin(async move {
            let guest = validate_reserve(input)?;
            if !valid_uuid_key(key) {
                return Err(invalid("a valid reservation key is required"));
            }
            let body = serde_json::json!({
                "propertyId": input.property_id,
                "guest": {
                    "name": guest.name,
                    "email": guest.email,
                    "phone": guest.phone
                },
                "notes": input.notes.trim(),
                "quoteToken": input.quote_token
            });
            let reply = self
                .post("reservations", &body.to_string(), None, Some(key), None)?
                .ok_or_else(bad)?;
            receipt_of(&data_of(&reply.body)?, &input.property_id, &guest)
        })
    }

    fn change_quote<'a>(
        &'a self,
        token: &'a str,
        kind: ChangeKind,
        items: &'a [EditRoom],
    ) -> Fut<'a, ChangeQuote> {
        Box::pin(async move {
            if !valid_link(token) {
                return Err(invalid("Enter the private booking link token."));
            }
            check_edits(kind, items)?;
            let body = serde_json::json!({
                "items": items.iter().map(|item| {
                    let mut row = serde_json::json!({ "stayId": item.stay_id });
                    if let Some(room) = &item.room {
                        row["room"] = serde_json::json!({
                            "typeId": room.type_id,
                            "rateId": room.rate_id,
                            "arrival": room.arrival,
                            "departure": room.departure,
                            "adults": room.adults,
                            "childAges": room.child_ages,
                            "quantity": room.quantity
                        });
                    }
                    row
                }).collect::<Vec<_>>()
            });
            let action = match kind {
                ChangeKind::Change => "change-quote",
                ChangeKind::Cancel => "cancel-quote",
            };
            let reply = self
                .post(action, &body.to_string(), Some(token), None, None)?
                .ok_or_else(bad)?;
            change_quote_of(&data_of(&reply.body)?, kind, items)
        })
    }

    fn change_confirm<'a>(
        &'a self,
        token: &'a str,
        kind: ChangeKind,
        proposal_token: &'a str,
        version: i64,
        key: &'a str,
        booking_id: &'a str,
        booking_number: &'a str,
    ) -> Fut<'a, ChangeReceipt> {
        Box::pin(async move {
            if !valid_link(token) {
                return Err(invalid("Enter the private booking link token."));
            }
            if proposal_token.is_empty()
                || proposal_token.chars().count() > 100_000
                || proposal_token
                    .chars()
                    .any(|ch| ch.is_whitespace() || ch.is_control())
                || version < 1
            {
                return Err(invalid("Review a new proposal."));
            }
            if !valid_uuid_key(key) {
                return Err(invalid("a valid confirmation key is required"));
            }
            if booking_id.is_empty() || booking_number.is_empty() {
                return Err(invalid("booking reference is required"));
            }
            let body = serde_json::json!({
                "proposalToken": proposal_token,
                "version": version
            });
            let action = match kind {
                ChangeKind::Change => "change-confirm",
                ChangeKind::Cancel => "cancel-confirm",
            };
            let reply = self
                .post(action, &body.to_string(), Some(token), Some(key), None)?
                .ok_or_else(bad)?;
            change_receipt_of(
                &data_of(&reply.body)?,
                kind,
                false,
                booking_id,
                booking_number,
            )
        })
    }

    fn cancel_booking<'a>(
        &'a self,
        token: &'a str,
        key: &'a str,
        version: i64,
        booking_id: &'a str,
        booking_number: &'a str,
    ) -> Fut<'a, ChangeReceipt> {
        Box::pin(async move {
            if !valid_link(token) {
                return Err(invalid("Enter the private booking link token."));
            }
            if !valid_command_key(key) {
                return Err(invalid("a valid cancellation key is required"));
            }
            if version < 1 {
                return Err(invalid("Review the booking, then try again."));
            }
            if booking_id.is_empty() || booking_number.is_empty() {
                return Err(invalid("booking reference is required"));
            }
            let body = serde_json::json!({ "version": version });
            let reply = self
                .post("cancel", &body.to_string(), Some(token), Some(key), None)?
                .ok_or_else(bad)?;
            change_receipt_of(
                &data_of(&reply.body)?,
                ChangeKind::Cancel,
                true,
                booking_id,
                booking_number,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = Context::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone)]
    struct Rec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        reply: Arc<(u16, String)>,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new((status, body.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    fn send(
        rec: &Rec,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        rec.log.lock().expect("log lock").push((
            method.to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        Ok(TransportResponse {
            status: rec.reply.0,
            body: rec.reply.1.clone(),
        })
    }

    impl Transport for Rec {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            send(self, "GET", url, headers, "")
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            send(self, "POST", url, headers, body)
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            send(self, "PATCH", url, headers, body)
        }
    }

    fn port(rec: Rec) -> HttpBookingPort<Rec> {
        HttpBookingPort::new(
            "https://acme.example",
            "acme",
            "https://acme.example",
            vec![
                ("authorization".to_owned(), "Bearer stale".to_owned()),
                ("idempotency-key".to_owned(), "stale".to_owned()),
            ],
            rec,
        )
        .expect("port")
    }

    fn search() -> SearchInput {
        SearchInput {
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-03".to_owned(),
            adults: 2,
            child_ages: vec![7],
            quantity: 1,
        }
    }

    fn hotel(id: &str) -> Value {
        serde_json::json!({
            "id": id,
            "name": "Hotel One",
            "description": "Sea view stay",
            "address": "1 Beach Road",
            "contactEmail": "stay@hotel.example",
            "contactPhone": "+66 2 000 0000",
            "currency": "THB",
            "checkIn": "14:00",
            "checkOut": "12:00",
            "timezone": "Asia/Bangkok",
            "images": [],
            "roomContent": [{"typeId": "deluxe", "description": "Sea view", "images": []}]
        })
    }

    fn quote(property_id: &str) -> Value {
        serde_json::json!({
            "propertyId": property_id,
            "currency": "THB",
            "total": 300000,
            "dueNow": 300000,
            "dueAtHotel": 0,
            "lines": [{
                "typeId": "deluxe",
                "rateId": "flex",
                "arrival": "2026-11-01",
                "departure": "2026-11-03",
                "adults": 2,
                "childAges": [7],
                "quantity": 1,
                "roomName": "Deluxe Sea View",
                "rateName": "Flexible",
                "inclusions": "Breakfast",
                "total": 300000,
                "dueNow": 300000,
                "dueAtHotel": 0,
                "nights": [{"date": "2026-11-01", "net": 250000, "service": 15000, "tax": 35000, "total": 300000}]
            }]
        })
    }

    fn data(data: Value) -> String {
        serde_json::json!({ "data": data }).to_string()
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn offers_all_hotels_request_shape_and_parse() {
        let body = data(serde_json::json!([
            {"hotel": hotel("hotel-1"), "offers": [quote("hotel-1")]},
            {"hotel": hotel("hotel-2"), "offers": []}
        ]));
        let rec = Rec::new(200, &body);
        let found = run(port(rec.clone()).offers(&search())).expect("offers read");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].hotel.id, "hotel-1");
        assert_eq!(found[0].offers.len(), 1);
        assert_eq!(found[0].offers[0].property_id, "hotel-1");
        assert_eq!(found[1].hotel.id, "hotel-2");
        assert!(found[1].offers.is_empty());
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/api/public/booking/acme/availability"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent.get("propertyId"), None);
        assert_eq!(sent["search"]["arrival"], json!("2026-11-01"));
        assert_eq!(sent["search"]["childAges"], json!([7]));
        assert_eq!(header(&calls[0].2, "authorization"), None);
        assert_eq!(header(&calls[0].2, "idempotency-key"), None);
        assert_eq!(header(&calls[0].2, "origin"), Some("https://acme.example"));
        assert_eq!(
            header(&calls[0].2, "content-type"),
            Some("application/json")
        );
    }

    #[test]
    fn offers_rejections_are_unavailable() {
        let duplicate = data(serde_json::json!([
            {"hotel": hotel("hotel-1"), "offers": []},
            {"hotel": hotel("hotel-1"), "offers": []}
        ]));
        assert!(matches!(
            run(port(Rec::new(200, &duplicate)).offers(&search())),
            Err(BookingError::Unavailable(_))
        ));
        let mismatch = data(serde_json::json!([
            {"hotel": hotel("hotel-1"), "offers": [quote("hotel-2")]}
        ]));
        assert!(matches!(
            run(port(Rec::new(200, &mismatch)).offers(&search())),
            Err(BookingError::Unavailable(_))
        ));
        let mut bad_quote = quote("hotel-1");
        bad_quote["total"] = json!(-1);
        let negative = data(serde_json::json!([
            {"hotel": hotel("hotel-1"), "offers": [bad_quote]}
        ]));
        assert!(matches!(
            run(port(Rec::new(200, &negative)).offers(&search())),
            Err(BookingError::Unavailable(_))
        ));
    }

    #[test]
    fn offers_validation_stays_local_and_denied_maps() {
        let rec = Rec::new(200, &data(serde_json::json!([])));
        let mut bad = search();
        bad.departure = bad.arrival.clone();
        assert!(matches!(
            run(port(rec.clone()).offers(&bad)),
            Err(BookingError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let denied = Rec::new(
            403,
            &serde_json::json!({"error": {"code": "FORBIDDEN", "message": "no"}}).to_string(),
        );
        assert_eq!(
            run(port(denied).offers(&search())),
            Err(BookingError::Unauthorized)
        );
        let missing = Rec::new(
            404,
            &serde_json::json!({"error": {"code": "NOT_FOUND", "message": "no"}}).to_string(),
        );
        assert_eq!(
            run(port(missing).offers(&search())),
            Err(BookingError::NotFound)
        );
    }

    fn err(status: u16, code: &str, message: &str) -> Rec {
        Rec::new(
            status,
            &serde_json::json!({"error": {"code": code, "message": message}}).to_string(),
        )
    }

    const KEY: &str = "01234567-89ab-4def-a123-456789abcdef";

    fn reserve_in() -> ReserveIn {
        ReserveIn {
            property_id: "hotel-1".to_owned(),
            guest: Guest {
                name: "Ada".to_owned(),
                email: "ada@example.com".to_owned(),
                phone: "+66 2 000 0000".to_owned(),
            },
            notes: String::new(),
            quote_token: "qt-1.sig".to_owned(),
        }
    }

    #[test]
    fn quote_rejection_codes_map_to_quote_rejected() {
        for (status, code, message) in [
            (409, "PMS_QUOTE_EXPIRED", "Your quote expired. Review a fresh quote"),
            (
                409,
                "PMS_QUOTE_CHANGED",
                "Price or policy changed. Review a fresh quote",
            ),
            (422, "PMS_QUOTE_INVALID", "Search again for a fresh quote"),
        ] {
            assert_eq!(
                run(port(err(status, code, message)).reserve(&reserve_in(), KEY)),
                Err(BookingError::QuoteRejected(message.to_owned()))
            );
        }
        assert_eq!(
            run(port(err(409, "PMS_QUOTE_INVALID", "Search again for a fresh quote"))
                .reserve(&reserve_in(), KEY)),
            Err(BookingError::Conflict(
                "Search again for a fresh quote".to_owned()
            ))
        );
        assert_eq!(
            run(port(err(
                409,
                "PMS_VERSION_CONFLICT",
                "Booking changed since this proposal"
            ))
            .reserve(&reserve_in(), KEY)),
            Err(BookingError::Conflict(
                "Booking changed since this proposal".to_owned()
            ))
        );
    }

    #[test]
    fn proposal_stale_code_maps_to_proposal_stale_only() {
        assert_eq!(
            run(port(err(
                409,
                "PMS_PROPOSAL_STALE",
                "Booking or quote changed. Review a new proposal"
            ))
            .change_confirm(
                "mgmt-1",
                ChangeKind::Change,
                "prop-1.sig",
                2,
                KEY,
                "res-1",
                "BKG-1"
            )),
            Err(BookingError::ProposalStale(
                "Booking or quote changed. Review a new proposal".to_owned()
            ))
        );
        assert_eq!(
            run(port(err(
                409,
                "PMS_QUOTE_CHANGED",
                "Price or terms changed. Review again"
            ))
            .change_confirm(
                "mgmt-1",
                ChangeKind::Cancel,
                "prop-1.sig",
                2,
                KEY,
                "res-1",
                "BKG-1"
            )),
            Err(BookingError::QuoteRejected(
                "Price or terms changed. Review again".to_owned()
            ))
        );
        assert_eq!(
            run(port(err(
                409,
                "PMS_CHANGE_PENDING",
                "Complete the pending change first"
            ))
            .change_confirm(
                "mgmt-1",
                ChangeKind::Change,
                "prop-1.sig",
                2,
                KEY,
                "res-1",
                "BKG-1"
            )),
            Err(BookingError::Conflict(
                "Complete the pending change first".to_owned()
            ))
        );
    }

    #[test]
    fn change_receipt_state_must_match_kind() {
        let bad_response = BookingError::Unavailable("invalid booking response".to_owned());
        let receipt = |state: &str| {
            data(
                serde_json::json!({"id": "res-1", "number": "BKG-1", "state": state}),
            )
        };
        for state in ["cancelled", "completed", "expired", "refund_review"] {
            assert_eq!(
                run(port(Rec::new(200, &receipt(state))).change_confirm(
                    "mgmt-1",
                    ChangeKind::Change,
                    "prop-1.sig",
                    2,
                    KEY,
                    "res-1",
                    "BKG-1"
                )),
                Err(bad_response.clone()),
                "change {state}"
            );
        }
        for state in ["expired", "refund_review"] {
            assert_eq!(
                run(port(Rec::new(200, &receipt(state))).change_confirm(
                    "mgmt-1",
                    ChangeKind::Cancel,
                    "prop-1.sig",
                    2,
                    KEY,
                    "res-1",
                    "BKG-1"
                )),
                Err(bad_response.clone()),
                "cancel-confirm {state}"
            );
            assert_eq!(
                run(port(Rec::new(200, &receipt(state)))
                    .cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")),
                Err(bad_response.clone()),
                "cancel {state}"
            );
        }
        assert_eq!(
            run(port(Rec::new(200, &receipt("confirmed")))
                .cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")),
            Err(bad_response.clone()),
            "cancel confirmed"
        );
        let ok = run(port(Rec::new(200, &receipt("confirmed"))).change_confirm(
            "mgmt-1",
            ChangeKind::Cancel,
            "prop-1.sig",
            2,
            KEY,
            "res-1",
            "BKG-1",
        ))
        .expect("partial cancel");
        assert_eq!(ok.state, "confirmed");
        let ok = run(port(Rec::new(200, &receipt("cancelled"))).change_confirm(
            "mgmt-1",
            ChangeKind::Cancel,
            "prop-1.sig",
            2,
            KEY,
            "res-1",
            "BKG-1",
        ))
        .expect("cancelled cancel-confirm");
        assert_eq!(ok.state, "cancelled");
        let ok = run(port(Rec::new(200, &receipt("completed"))).change_confirm(
            "mgmt-1",
            ChangeKind::Cancel,
            "prop-1.sig",
            2,
            KEY,
            "res-1",
            "BKG-1",
        ))
        .expect("completed cancel-confirm");
        assert_eq!(ok.state, "completed");
        let ok = run(port(Rec::new(200, &receipt("completed"))).cancel_booking(
            "mgmt-1",
            "cancel-key-1",
            2,
            "res-1",
            "BKG-1",
        ))
        .expect("completed cancel");
        assert_eq!(ok.state, "completed");
        let ok = run(port(Rec::new(200, &receipt("confirmed"))).change_confirm(
            "mgmt-1",
            ChangeKind::Change,
            "prop-1.sig",
            2,
            KEY,
            "res-1",
            "BKG-1",
        ))
        .expect("applied change");
        assert_eq!(ok.state, "confirmed");
        let pending = data(serde_json::json!({
            "id": "res-1", "number": "BKG-1", "state": "payment_pending",
            "attemptToken": "pay-9.sig", "expiresAt": 1793600000,
            "checkoutUrl": "https://checkout.stripe.com/c/pay/cs_2"
        }));
        let ok = run(port(Rec::new(200, &pending)).cancel_booking(
            "mgmt-1",
            "cancel-key-1",
            2,
            "res-1",
            "BKG-1",
        ))
        .expect("fee-due cancel");
        assert_eq!(ok.state, "payment_pending");
    }

    #[test]
    fn mutating_keys_match_owner_uuid_rule() {
        let key = reserve_key("0123456789abcdef0123456789abcdef").expect("key");
        assert_eq!(key.len(), 36);
        assert!(valid_uuid_key(&key));
        assert_eq!(
            reserve_key("0123456789abcdef0123456789abcdef"),
            Some(key.clone())
        );
        for bad in [
            "res-key-1",
            "key-1",
            "0123456789abcdef0123456789abcdef",
            "01234567-89ab-4def-a123-456789abcdeg",
        ] {
            let rec = Rec::new(200, "{}");
            assert!(matches!(
                run(port(rec.clone()).reserve(&reserve_in(), bad)),
                Err(BookingError::Invalid(_))
            ));
            assert!(matches!(
                run(port(rec.clone()).change_confirm(
                    "mgmt-1",
                    ChangeKind::Change,
                    "prop-1.sig",
                    2,
                    bad,
                    "res-1",
                    "BKG-1"
                )),
                Err(BookingError::Invalid(_))
            ));
            assert!(rec.calls().is_empty(), "{bad}");
        }
        let denied = err(403, "FORBIDDEN", "no");
        assert_eq!(
            run(port(denied.clone()).cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")),
            Err(BookingError::Unauthorized)
        );
        assert_eq!(denied.calls().len(), 1);
        let short = Rec::new(200, "{}");
        assert!(matches!(
            run(port(short.clone()).cancel_booking("mgmt-1", "key-1", 2, "res-1", "BKG-1")),
            Err(BookingError::Invalid(_))
        ));
        assert!(short.calls().is_empty());
    }

    #[test]
    fn quote_grant_pins_lines_to_requested_rooms() {
        let room = RoomChoice {
            type_id: "deluxe".to_owned(),
            rate_id: "flex".to_owned(),
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-03".to_owned(),
            adults: 2,
            child_ages: vec![7],
            quantity: 1,
        };
        let mut second = room.clone();
        second.type_id = "suite".to_owned();
        second.rate_id = "saver".to_owned();
        second.quantity = 2;
        let grant = |value: Value| data(serde_json::json!({ "token": "qt-1.sig", "quote": value }));
        let bad = || BookingError::Unavailable("invalid booking response".to_owned());
        let ok = run(
            port(Rec::new(200, &grant(quote("hotel-1")))).quote("hotel-1", &[room.clone()]),
        )
        .expect("matching quote");
        assert_eq!(ok.quote.lines.len(), 1);
        let mut extra = quote("hotel-1");
        let first = extra["lines"][0].clone();
        extra["lines"].as_array_mut().expect("lines").push(first);
        assert_eq!(
            run(port(Rec::new(200, &grant(extra))).quote("hotel-1", &[room.clone()])),
            Err(bad())
        );
        let mut shifted = quote("hotel-1");
        shifted["lines"][0]["arrival"] = json!("2026-11-02");
        assert_eq!(
            run(port(Rec::new(200, &grant(shifted))).quote("hotel-1", &[room.clone()])),
            Err(bad())
        );
        assert_eq!(
            run(
                port(Rec::new(200, &grant(quote("hotel-1"))))
                    .quote("hotel-1", &[room.clone(), second.clone()])
            ),
            Err(bad())
        );
        let mut pair = quote("hotel-1");
        let mut line = pair["lines"][0].clone();
        line["typeId"] = json!("suite");
        line["rateId"] = json!("saver");
        line["quantity"] = json!(2);
        pair["lines"].as_array_mut().expect("lines").push(line);
        let ok = run(port(Rec::new(200, &grant(pair))).quote("hotel-1", &[room, second]))
            .expect("matching pair quote");
        assert_eq!(ok.quote.lines.len(), 2);
        assert_eq!(ok.quote.lines[1].type_id, "suite");
        assert_eq!(ok.quote.lines[1].quantity, 2);
    }

    #[test]
    fn change_quote_pins_item_quote_to_requested_room() {
        let bad = BookingError::Unavailable("invalid booking response".to_owned());
        let room = RoomChoice {
            type_id: "deluxe".to_owned(),
            rate_id: "flex".to_owned(),
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-03".to_owned(),
            adults: 2,
            child_ages: vec![7],
            quantity: 1,
        };
        let edit = |stay: &str| EditRoom {
            stay_id: stay.to_owned(),
            room: Some(room.clone()),
        };
        let row = |stay: &str, quoted: Value, new_total: i64| {
            json!({
                "stayId": stay, "oldTotal": 300000, "newTotal": new_total,
                "fee": 0, "dueAtHotel": 0, "dueNow": 300000, "refund": 0,
                "quote": quoted
            })
        };
        let body = |rows: Vec<Value>| {
            data(json!({
                "token": "prop-1.sig",
                "proposal": {
                    "reservationId": "res-1", "version": 2, "kind": "change",
                    "expiresAt": 1793500000,
                    "dueNow": 300000 * rows.len() as i64,
                    "refund": 0, "fee": 0, "items": rows
                }
            }))
        };
        let ok = run(
            port(Rec::new(200, &body(vec![row("room-1", quote("hotel-1"), 300000)])))
                .change_quote("mgmt-1", ChangeKind::Change, &[edit("room-1")]),
        )
        .expect("matching item quote");
        assert_eq!(
            ok.items[0].quote.as_ref().expect("item quote").total,
            300000
        );
        let ok = run(port(Rec::new(
            200,
            &body(vec![
                row("room-1", quote("hotel-1"), 300000),
                row("room-2", quote("hotel-1"), 300000),
            ]),
        ))
        .change_quote(
            "mgmt-1",
            ChangeKind::Change,
            &[edit("room-1"), edit("room-2")],
        ))
        .expect("matching pair quotes");
        assert_eq!(ok.items.len(), 2);
        let mut shifted = quote("hotel-1");
        shifted["lines"][0]["arrival"] = json!("2026-11-02");
        assert_eq!(
            run(port(Rec::new(200, &body(vec![row("room-1", shifted, 300000)])))
                .change_quote("mgmt-1", ChangeKind::Change, &[edit("room-1")])),
            Err(bad.clone())
        );
        let mut saver = quote("hotel-1");
        saver["lines"][0]["rateId"] = json!("saver");
        assert_eq!(
            run(port(Rec::new(200, &body(vec![row("room-1", saver, 300000)])))
                .change_quote("mgmt-1", ChangeKind::Change, &[edit("room-1")])),
            Err(bad.clone())
        );
        assert_eq!(
            run(port(Rec::new(
                200,
                &body(vec![row("room-1", quote("hotel-1"), 299999)])
            ))
            .change_quote("mgmt-1", ChangeKind::Change, &[edit("room-1")])),
            Err(bad.clone())
        );
        assert_eq!(
            run(port(Rec::new(
                200,
                &body(vec![
                    row("room-1", quote("hotel-1"), 300000),
                    row("room-2", quote("hotel-2"), 300000),
                ])
            ))
            .change_quote(
                "mgmt-1",
                ChangeKind::Change,
                &[edit("room-1"), edit("room-2")]
            )),
            Err(bad)
        );
    }

    #[test]
    fn default_search_uses_today_plus_one_and_two_adults() {
        let found = default_search("2026-11-01").expect("valid today");
        assert_eq!(found.arrival, "2026-11-01");
        assert_eq!(found.departure, "2026-11-02");
        assert_eq!(found.adults, 2);
        assert!(found.child_ages.is_empty());
        assert_eq!(found.quantity, 1);
        let leap = default_search("2028-02-28").expect("leap eve");
        assert_eq!(leap.departure, "2028-02-29");
        assert_eq!(default_search("2026-02-30"), None);
        assert_eq!(default_search(""), None);
        assert_eq!(default_search("9999-12-31"), None);
    }

    #[test]
    fn directory_sorts_by_name_slug_then_id() {
        let row = |slug: &str, id: &str, name: &str| DirectoryEntry {
            slug: slug.to_owned(),
            id: id.to_owned(),
            name: name.to_owned(),
            description: String::new(),
            address: String::new(),
            images: Vec::new(),
        };
        let mut rows = vec![
            row("globex", "h-2", "Same"),
            row("acme", "h-9", "Same"),
            row("acme", "h-1", "Alpha"),
        ];
        sort_directory(&mut rows);
        let keys: Vec<(String, String)> =
            rows.iter().map(|entry| (entry.slug.clone(), entry.id.clone())).collect();
        assert_eq!(
            keys,
            vec![
                ("acme".to_owned(), "h-1".to_owned()),
                ("acme".to_owned(), "h-9".to_owned()),
                ("globex".to_owned(), "h-2".to_owned()),
            ]
        );
    }

    #[test]
    fn directory_reads_each_public_slug_catalog() {
        let body = serde_json::json!({ "data": [hotel("h-2"), hotel("h-1")] }).to_string();
        let rec = Rec::new(200, &body);
        let found = run(
            port(rec.clone())
                .with_directory_slugs(vec!["globex".to_owned(), "acme".to_owned()])
                .directory(),
        )
        .expect("directory");
        assert_eq!(found.len(), 4);
        assert_eq!(found[0].slug, "acme");
        assert_eq!(found[0].id, "h-1");
        assert_eq!(found[0].name, "Hotel One");
        assert_eq!(found[3].slug, "globex");
        assert_eq!(found[3].id, "h-2");
        let urls: Vec<String> = rec.calls().into_iter().map(|(_, url, _, _)| url).collect();
        assert!(
            urls.iter()
                .any(|url| url.contains("/api/public/booking/globex/catalog")),
            "{urls:?}"
        );
        assert!(
            urls.iter()
                .any(|url| url.contains("/api/public/booking/acme/catalog")),
            "{urls:?}"
        );
        let single = run(port(Rec::new(200, &body)).directory()).expect("single directory");
        assert_eq!(single.len(), 2);
        assert!(single.iter().all(|entry| entry.slug == "acme"));
    }

    #[test]
    fn directory_is_empty_when_booking_pilot_is_disabled() {
        let disabled = err(
            404,
            "BOOKING_COMING_SOON",
            "Online booking is not available in the pilot",
        );
        assert_eq!(run(port(disabled).directory()), Ok(Vec::new()));
        let missing = err(404, "NOT_FOUND", "Not found.");
        assert_eq!(
            run(port(missing).directory()),
            Err(BookingError::NotFound)
        );
    }

    #[test]
    fn payment_status_is_none_when_booking_pilot_is_disabled() {
        let disabled = err(
            404,
            "BOOKING_COMING_SOON",
            "Online booking is not available in the pilot",
        );
        assert_eq!(
            run(port(disabled).payment_status("pay-1.sig", Some("hotel-1"))),
            Ok(None)
        );
        let generic = err(404, "NOT_FOUND", "Not found.");
        assert_eq!(
            run(port(generic).payment_status("pay-1.sig", Some("hotel-1"))),
            Err(BookingError::NotFound)
        );
    }

    #[test]
    fn directory_dedupes_repeated_slugs() {
        let body = serde_json::json!({ "data": [hotel("h-1")] }).to_string();
        let rec = Rec::new(200, &body);
        let found = run(
            port(rec.clone())
                .with_directory_slugs(vec![
                    "acme".to_owned(),
                    "globex".to_owned(),
                    "acme".to_owned(),
                ])
                .directory(),
        )
        .expect("directory");
        assert_eq!(found.len(), 2);
        assert_eq!(rec.calls().len(), 2);
    }

    #[test]
    fn directory_explicit_empty_slugs_reads_nothing() {
        let body = serde_json::json!({ "data": [hotel("h-1")] }).to_string();
        let rec = Rec::new(200, &body);
        let found = run(port(rec.clone()).with_directory_slugs(Vec::new()).directory())
            .expect("directory");
        assert!(found.is_empty());
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn stale_identity_headers_never_reach_transport() {
        let stale = |name: &str| (name.to_owned(), "stale".to_owned());
        let headers = vec![
            stale("cookie"),
            stale("authorization"),
            stale("x-erpx-context-company"),
            stale("X-ERPX-Context-Company"),
            stale("x-erpx-context-assignment"),
            stale("x-erpx-context-revision"),
            stale("x-erpx-context-assignment-version"),
            stale("x-erpx-workspace-branch"),
            stale("x-erpx-workspace-department"),
            stale("x-erpx-context-branch"),
            stale("x-erpx-context-department"),
            stale("x-erpx-context-module"),
            stale("x-erpx-context-destination"),
            stale("x-erpx-context-proof"),
            stale("x-erpx-context-role"),
            stale("x-erpx-context-roles"),
            stale("x-erpx-requested-company"),
            stale("x-erpx-context-user"),
            stale("x-erpx-context-permissions"),
            stale("x-erpx-context-branch-id"),
            stale("x-erpx-context-department-id"),
            stale("x-erpx-context-actor"),
            stale("x-erpx-context-holding"),
            stale("x-erpx-context-session"),
            stale("x-erpx-context-expires-at"),
            stale("x-erpx-context-record"),
            stale("X-ERPX-Context-Record"),
            stale("x-erpx-context-modules"),
            ("x-custom".to_owned(), "keep".to_owned()),
        ];
        let blocked = [
            "cookie",
            "x-erpx-context-company",
            "x-erpx-context-assignment",
            "x-erpx-context-revision",
            "x-erpx-context-assignment-version",
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
            "x-erpx-context-branch",
            "x-erpx-context-department",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-requested-company",
            "x-erpx-context-user",
            "x-erpx-context-permissions",
            "x-erpx-context-branch-id",
            "x-erpx-context-department-id",
            "x-erpx-context-actor",
            "x-erpx-context-holding",
            "x-erpx-context-session",
            "x-erpx-context-expires-at",
            "x-erpx-context-record",
            "x-erpx-context-modules",
        ];
        let count = |sent: &[(String, String)], name: &str| {
            sent.iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .count()
        };
        let denied = err(403, "FORBIDDEN", "no");
        let denied_port = HttpBookingPort::new(
            "https://acme.example",
            "acme",
            "https://acme.example",
            headers.clone(),
            denied.clone(),
        )
        .expect("port");
        assert_eq!(
            run(denied_port.document("mgmt-1", "doc-1")),
            Err(BookingError::Unauthorized)
        );
        let denied_calls = denied.calls();
        let sent = &denied_calls[0].2;
        for name in blocked {
            assert_eq!(count(sent, name), 0, "{name}");
        }
        let auth: Vec<&str> = sent
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case("authorization"))
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(auth, vec!["Bearer mgmt-1"]);
        assert_eq!(header(sent, "x-custom"), Some("keep"));
        assert_eq!(header(sent, "accept"), Some("application/json"));
        assert_eq!(header(sent, "origin"), Some("https://acme.example"));
        assert_eq!(header(sent, "content-type"), Some("application/json"));
        let listed = Rec::new(200, &data(serde_json::json!([hotel("hotel-1")])));
        let listed_port = HttpBookingPort::new(
            "https://acme.example",
            "acme",
            "https://acme.example",
            headers,
            listed.clone(),
        )
        .expect("port");
        assert_eq!(run(listed_port.catalog()).expect("catalog").len(), 1);
        let listed_calls = listed.calls();
        let sent = &listed_calls[0].2;
        for name in blocked {
            assert_eq!(count(sent, name), 0, "{name}");
        }
        assert_eq!(count(sent, "authorization"), 0);
        assert_eq!(header(sent, "x-custom"), Some("keep"));
    }

    #[test]
    fn stale_context_record_never_reaches_directory_or_payment_gets() {
        let headers = vec![
            ("x-erpx-context-record".to_owned(), "stale-1".to_owned()),
            ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-2".to_owned()),
            ("X-ErPx-CoNtExT-ReCoRd".to_owned(), "stale-3".to_owned()),
            ("authorization".to_owned(), "Bearer stale".to_owned()),
            ("x-custom".to_owned(), "keep".to_owned()),
        ];
        let count = |sent: &[(String, String)], name: &str| {
            sent.iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .count()
        };
        let listed = Rec::new(200, &data(serde_json::json!([hotel("hotel-1")])));
        let listed_port = HttpBookingPort::new(
            "https://acme.example",
            "acme",
            "https://acme.example",
            headers.clone(),
            listed.clone(),
        )
        .expect("port");
        assert_eq!(run(listed_port.directory()).expect("directory").len(), 1);
        let listed_calls = listed.calls();
        assert_eq!(listed_calls[0].0, "GET");
        let sent = &listed_calls[0].2;
        assert_eq!(count(sent, "x-erpx-context-record"), 0);
        assert_eq!(count(sent, "authorization"), 0);
        assert_eq!(header(sent, "x-custom"), Some("keep"));
        let missing = err(404, "PMS_PAYMENT_NOT_FOUND", "no");
        let missing_port = HttpBookingPort::new(
            "https://acme.example",
            "acme",
            "https://acme.example",
            headers,
            missing.clone(),
        )
        .expect("port");
        assert_eq!(run(missing_port.payment_status("attempt-1", None)), Ok(None));
        let missing_calls = missing.calls();
        assert_eq!(missing_calls[0].0, "GET");
        let sent = &missing_calls[0].2;
        assert_eq!(count(sent, "x-erpx-context-record"), 0);
        assert_eq!(count(sent, "authorization"), 0);
        assert_eq!(header(sent, "x-custom"), Some("keep"));
    }

    #[test]
    fn hotel_accepts_fractional_size_sqm_and_rejects_out_of_range() {
        let sized = |size: Value| {
            let mut value = hotel("hotel-1");
            value["roomContent"][0]["sizeSqm"] = size;
            hotel_of(&value)
        };
        assert_eq!(
            sized(json!(42.5)).expect("fractional").rooms[0].size_sqm,
            Some(43)
        );
        assert_eq!(
            sized(json!(42.4)).expect("fractional").rooms[0].size_sqm,
            Some(42)
        );
        assert_eq!(
            sized(json!(42)).expect("integer").rooms[0].size_sqm,
            Some(42)
        );
        assert_eq!(
            sized(json!(10000)).expect("max").rooms[0].size_sqm,
            Some(10000)
        );
        for bad in [json!(0), json!(-1), json!(10000.5), json!("42.5"), json!(true)] {
            assert_eq!(sized(bad), None);
        }
    }

    #[test]
    fn constructor_rejects_cross_origin_and_traversal_slug() {
        let rec = Rec::new(200, "{}");
        for (slug, origin) in [
            ("acme", "https://evil.example"),
            ("acme", "https://globex.example"),
            ("acme", "https://acme.evil.example"),
            ("acme", "https://acme.evil.example.test"),
            ("..", "https://acme.example"),
            (".", "https://acme.example"),
            ("has space", "https://acme.example"),
        ] {
            assert!(
                matches!(
                    HttpBookingPort::new(
                        "https://acme.example",
                        slug,
                        origin,
                        vec![],
                        rec.clone()
                    ),
                    Err(BookingError::Invalid(_))
                ),
                "{slug} {origin}"
            );
        }
        assert!(rec.calls().is_empty());
        assert!(
            HttpBookingPort::new(
                "https://api.example.test",
                "acme",
                "https://acme.example.test",
                vec![],
                rec.clone()
            )
            .is_ok()
        );
        assert!(
            HttpBookingPort::new(
                "https://acme.example",
                "acme",
                "https://localhost:3100",
                vec![],
                rec
            )
            .is_ok()
        );
    }
}

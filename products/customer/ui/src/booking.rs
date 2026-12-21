use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::booking::{date_days, valid_origin, valid_property_id, valid_token};
use erpx_client::wire::{data_envelope, escape, text_of, valid_command_key};
use erpx_client::{Transport, TransportResponse};
use serde_json::Value;

use crate::port::{CTX_HEADERS, CustomerError, Fut, map_status};

const CSS: &str = include_str!("customer.css");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomContent {
    pub type_id: String,
    pub description: String,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferGroup {
    pub hotel: Hotel,
    pub offers: Vec<Quote>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Quoted {
    pub quote: Quote,
    pub token: String,
}

impl std::fmt::Debug for Quoted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Quoted")
            .field("quote", &self.quote)
            .field("token", &"***")
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomSelection {
    pub type_id: String,
    pub rate_id: String,
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub child_ages: Vec<i64>,
    pub quantity: i64,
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
pub struct GuestInput {
    pub name: String,
    pub email: String,
    pub phone: String,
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
    pub checkout_url: Option<String>,
    pub attempt_token: Option<String>,
    pub expires_at: Option<i64>,
    pub refund_state: Option<String>,
}

impl std::fmt::Debug for Receipt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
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
            .field("checkout_url", &self.checkout_url)
            .field("attempt_token", &self.attempt_token.as_ref().map(|_| "***"))
            .field("expires_at", &self.expires_at)
            .field("refund_state", &self.refund_state)
            .finish()
    }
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

impl std::fmt::Debug for PaymentStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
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
pub struct ManagedRoom {
    pub id: String,
    pub room_name: String,
    pub arrival: String,
    pub departure: String,
    pub state: String,
    pub type_id: String,
    pub rate_id: String,
    pub adults: i64,
    pub child_ages: Vec<i64>,
    pub nights_total: i64,
    pub policy_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditableRate {
    pub id: String,
    pub type_id: String,
    pub name: String,
    pub room_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManageRefund {
    pub id: String,
    pub amount_minor: i64,
    pub state: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManageDocument {
    pub id: String,
    pub kind: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManageHistory {
    pub at: i64,
    pub action: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PendingChange {
    pub attempt_token: String,
    pub expires_at: i64,
}

impl std::fmt::Debug for PendingChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingChange")
            .field("attempt_token", &"***")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedBooking {
    pub id: String,
    pub number: String,
    pub state: String,
    pub hotel_name: String,
    pub hotel_address: String,
    pub hotel_contact_email: String,
    pub hotel_contact_phone: String,
    pub guest_name: String,
    pub currency: String,
    pub total: i64,
    pub payment_state: String,
    pub rooms: Vec<ManagedRoom>,
    pub purchases_new_work: bool,
    pub purchases_settle_existing: bool,
    pub purchases_history: bool,
    pub editable_rates: Vec<EditableRate>,
    pub refunds: Vec<ManageRefund>,
    pub documents: Vec<ManageDocument>,
    pub history: Vec<ManageHistory>,
    pub due_at_hotel: Option<i64>,
    pub pending_change: Option<PendingChange>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeItemDraft {
    pub stay_id: String,
    pub type_id: String,
    pub rate_id: String,
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub child_ages: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeQuoteItem {
    pub stay_id: String,
    pub old_total: i64,
    pub new_total: i64,
    pub fee: i64,
    pub due_at_hotel: i64,
    pub due_now: i64,
    pub refund: i64,
    pub quote_total: Option<i64>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ChangeQuote {
    pub token: String,
    pub items: Vec<ChangeQuoteItem>,
    pub fee: i64,
    pub due_now: i64,
    pub refund: i64,
}

impl std::fmt::Debug for ChangeQuote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChangeQuote")
            .field("token", &"***")
            .field("items", &self.items)
            .field("fee", &self.fee)
            .field("due_now", &self.due_now)
            .field("refund", &self.refund)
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
}

impl std::fmt::Debug for ChangeReceipt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChangeReceipt")
            .field("id", &self.id)
            .field("number", &self.number)
            .field("state", &self.state)
            .field("checkout_url", &self.checkout_url)
            .field("attempt_token", &"***")
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestDocumentEntry {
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
    pub entries: Vec<GuestDocumentEntry>,
}

fn bad_response() -> CustomerError {
    CustomerError::Unavailable("invalid booking response".into())
}

fn invalid(message: &str) -> CustomerError {
    CustomerError::Invalid(message.into())
}

pub fn money_text(currency: &str, amount_minor: i64) -> String {
    let sign = if amount_minor < 0 { "-" } else { "" };
    let magnitude = amount_minor.unsigned_abs();
    format!(
        "{currency} {sign}{}.{:02}",
        magnitude / 100,
        magnitude % 100
    )
}

pub fn checkout_url_ok(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    if rest.is_empty()
        || value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\\')
    {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    authority == "checkout.stripe.com"
}

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_GROUPS: usize = 200;
const MAX_OFFERS: usize = 200;
const MAX_LINES: usize = 200;
const MAX_NIGHTS: usize = 365;
const MAX_ROOMS: usize = 200;
const MAX_CHILD_AGES: usize = 20;

fn present_text(value: &Value, field: &str, max: usize) -> Option<String> {
    let text = text_of(value, field)?;
    if text.is_empty() || text.len() > max || text.chars().any(char::is_control) {
        return None;
    }
    Some(text.to_owned())
}

fn present_body(value: &Value, field: &str, max: usize) -> Option<String> {
    let text = text_of(value, field)?;
    let invalid = text
        .chars()
        .any(|ch| ch.is_control() && ch != '\n' && ch != '\t');
    if text.len() > max || invalid {
        return None;
    }
    Some(text.to_owned())
}

fn amount_value(raw: &Value) -> Option<i64> {
    let amount = raw.as_i64()?;
    if raw.as_f64().is_some_and(|number| number.fract() != 0.0) {
        return None;
    }
    ((0..=MAX_SAFE).contains(&amount)).then_some(amount)
}

fn amount_of(value: &Value, field: &str) -> Option<i64> {
    amount_value(value.get(field)?)
}

pub fn parse_child_ages(text: &str) -> Result<Vec<i64>, CustomerError> {
    let mut ages = Vec::new();
    for part in text.split(|ch: char| ch == ',' || ch.is_whitespace()) {
        if part.is_empty() {
            continue;
        }
        let age: i64 = part
            .parse()
            .map_err(|_| invalid("Child ages must be whole years from 0 to 17."))?;
        if !(0..=17).contains(&age) {
            return Err(invalid("Child ages must be whole years from 0 to 17."));
        }
        ages.push(age);
    }
    if ages.len() > 20 {
        return Err(invalid("At most 20 child ages are allowed."));
    }
    Ok(ages)
}

pub fn validate_search(search: &SearchInput) -> Result<(), CustomerError> {
    let arrival =
        date_days(&search.arrival).ok_or_else(|| invalid("Choose a valid check-in date."))?;
    let departure =
        date_days(&search.departure).ok_or_else(|| invalid("Choose a valid check-out date."))?;
    let nights = departure - arrival;
    if !(1..=365).contains(&nights) {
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

pub fn validate_guest(guest: &GuestInput) -> Result<GuestInput, CustomerError> {
    let name = guest.name.trim().to_owned();
    let email = guest.email.trim().to_owned();
    let phone = guest.phone.trim().to_owned();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(invalid("Enter the guest full name."));
    }
    let email_ok = email.chars().count() <= 254
        && !email
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
        && email.matches("@").count() == 1
        && email.split_once("@").is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains(".")
                && !domain.starts_with(".")
                && !domain.ends_with(".")
        });
    if !email_ok {
        return Err(invalid("Enter a valid guest email address."));
    }
    if phone.is_empty() || phone.chars().count() > 80 {
        return Err(invalid("Enter the guest phone number."));
    }
    Ok(GuestInput { name, email, phone })
}

pub fn hotel_of(value: &Value) -> Option<Hotel> {
    let id = present_text(value, "id", 200)?;
    let room_rows = value.get("roomContent")?.as_array()?;
    if room_rows.len() > MAX_ROOMS {
        return None;
    }
    let mut rooms = Vec::new();
    for room in room_rows {
        let room = RoomContent {
            type_id: present_text(room, "typeId", 128)?,
            description: present_body(room, "description", 10_000)?,
        };
        if rooms.iter().any(|seen: &RoomContent| seen.type_id == room.type_id) {
            return None;
        }
        rooms.push(room);
    }
    Some(Hotel {
        id,
        name: present_text(value, "name", 500)?,
        description: present_body(value, "description", 10_000)?,
        address: present_text(value, "address", 1000)?,
        contact_email: present_text(value, "contactEmail", 254)?,
        contact_phone: present_text(value, "contactPhone", 80)?,
        currency: present_text(value, "currency", 8)?,
        check_in: present_text(value, "checkIn", 32)?,
        check_out: present_text(value, "checkOut", 32)?,
        timezone: present_text(value, "timezone", 100)?,
        rooms,
    })
}

fn quote_line_of(value: &Value) -> Option<QuoteLine> {
    let night_rows = value.get("nights")?.as_array()?;
    if night_rows.is_empty() || night_rows.len() > MAX_NIGHTS {
        return None;
    }
    let mut nights = Vec::new();
    for night in night_rows {
        let night = Night {
            date: present_text(night, "date", 32)?,
            net: amount_of(night, "net")?,
            service: amount_of(night, "service")?,
            tax: amount_of(night, "tax")?,
            total: amount_of(night, "total")?,
        };
        if nights.iter().any(|seen: &Night| seen.date == night.date) {
            return None;
        }
        nights.push(night);
    }
    let age_rows = value.get("childAges")?.as_array()?;
    if age_rows.len() > MAX_CHILD_AGES {
        return None;
    }
    let mut child_ages = Vec::new();
    for age in age_rows {
        let age = amount_value(age)?;
        if !(0..=17).contains(&age) {
            return None;
        }
        child_ages.push(age);
    }
    let adults = amount_of(value, "adults")?;
    if !(1..=50).contains(&adults) {
        return None;
    }
    let quantity = amount_of(value, "quantity")?;
    if !(1..=20).contains(&quantity) {
        return None;
    }
    Some(QuoteLine {
        type_id: present_text(value, "typeId", 128)?,
        rate_id: present_text(value, "rateId", 128)?,
        arrival: present_text(value, "arrival", 32)?,
        departure: present_text(value, "departure", 32)?,
        adults,
        child_ages,
        quantity,
        room_name: present_text(value, "roomName", 500)?,
        rate_name: present_text(value, "rateName", 500)?,
        inclusions: present_body(value, "inclusions", 10_000)?,
        total: amount_of(value, "total")?,
        due_now: amount_of(value, "dueNow")?,
        due_at_hotel: amount_of(value, "dueAtHotel")?,
        nights,
    })
}

pub fn quote_of(value: &Value) -> Option<Quote> {
    let line_rows = value.get("lines")?.as_array()?;
    if line_rows.is_empty() || line_rows.len() > MAX_LINES {
        return None;
    }
    let mut lines = Vec::new();
    for line in line_rows {
        let line = quote_line_of(line)?;
        if lines
            .iter()
            .any(|seen: &QuoteLine| seen.type_id == line.type_id && seen.rate_id == line.rate_id)
        {
            return None;
        }
        lines.push(line);
    }
    let policy_text = match value.get("policy") {
        None | Some(Value::Null) => None,
        Some(policy) => Some(present_body(policy, "text", 10_000)?),
    };
    let property_id = present_text(value, "propertyId", 128)?;
    if !valid_property_id(&property_id) {
        return None;
    }
    Some(Quote {
        property_id,
        currency: present_text(value, "currency", 8)?,
        total: amount_of(value, "total")?,
        due_now: amount_of(value, "dueNow")?,
        due_at_hotel: amount_of(value, "dueAtHotel")?,
        lines,
        policy_text,
    })
}

pub fn offers_of(data: &Value) -> Result<Vec<OfferGroup>, CustomerError> {
    let bad = bad_response;
    let rows = data.as_array().ok_or_else(bad)?;
    if rows.len() > MAX_GROUPS {
        return Err(bad());
    }
    let mut groups = Vec::new();
    for row in rows {
        let hotel = hotel_of(row.get("hotel").ok_or_else(bad)?).ok_or_else(bad)?;
        if groups.iter().any(|seen: &OfferGroup| seen.hotel.id == hotel.id) {
            return Err(bad());
        }
        let offer_rows = row
            .get("offers")
            .ok_or_else(bad)?
            .as_array()
            .ok_or_else(bad)?;
        if offer_rows.len() > MAX_OFFERS {
            return Err(bad());
        }
        let mut offers = Vec::new();
        for offer in offer_rows {
            let quote = quote_of(offer).ok_or_else(bad)?;
            if quote.property_id != hotel.id {
                return Err(bad());
            }
            offers.push(quote);
        }
        groups.push(OfferGroup { hotel, offers });
    }
    Ok(groups)
}

pub fn quoted_of(data: &Value) -> Result<Quoted, CustomerError> {
    let bad = bad_response;
    let token = text_of(data, "token").ok_or_else(bad)?;
    if token.is_empty()
        || token.chars().count() > 100_000
        || token
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(bad());
    }
    Ok(Quoted {
        quote: quote_of(data.get("quote").ok_or_else(bad)?).ok_or_else(bad)?,
        token: token.to_owned(),
    })
}

pub fn receipt_of(
    data: &Value,
    property_id: &str,
    guest: &GuestInput,
) -> Result<Receipt, CustomerError> {
    let bad = bad_response;
    let hotel = data.get("hotel").ok_or_else(bad)?;
    if text_of(hotel, "id") != Some(property_id) {
        return Err(bad());
    }
    let state = text_of(data, "state").ok_or_else(bad)?;
    if ![
        "confirmed",
        "payment_pending",
        "expired",
        "refund_review",
        "cancelled",
    ]
    .contains(&state)
    {
        return Err(bad());
    }
    let payment_state = text_of(data, "paymentState").ok_or_else(bad)?;
    if !["received", "pay_at_hotel"].contains(&payment_state) {
        return Err(bad());
    }
    if text_of(data, "currency") != Some("THB") {
        return Err(bad());
    }
    let guest_value = data.get("guest").ok_or_else(bad)?;
    if text_of(guest_value, "name") != Some(guest.name.as_str())
        || text_of(guest_value, "email") != Some(guest.email.as_str())
    {
        return Err(bad());
    }
    let checkout_url = match data.get("checkoutUrl") {
        None | Some(Value::Null) => None,
        Some(Value::String(url)) if checkout_url_ok(url) => Some(url.clone()),
        Some(_) => return Err(bad()),
    };
    let refund_state = match data.get("refundState") {
        None | Some(Value::Null) => None,
        Some(Value::String(text))
            if !text.is_empty()
                && text.len() <= 64
                && !text.chars().any(char::is_control) =>
        {
            Some(text.clone())
        }
        Some(_) => return Err(bad()),
    };
    let attempt_token = match data.get("attemptToken") {
        None => None,
        Some(Value::String(text)) if valid_token(text) => Some(text.clone()),
        Some(_) => return Err(bad()),
    };
    let expires_at = match data.get("expiresAt") {
        None => None,
        Some(raw) => Some(
            raw.as_i64()
                .filter(|value| (1..=MAX_SAFE).contains(value))
                .ok_or_else(bad)?,
        ),
    };
    if attempt_token.is_some() && expires_at.is_none() {
        return Err(bad());
    }
    if state == "payment_pending"
        && (attempt_token.is_none()
            || checkout_url
                .as_deref()
                .is_none_or(|url| !checkout_url_ok(url)))
    {
        return Err(bad());
    }
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .filter(|value| (1..=MAX_SAFE).contains(value))
        .ok_or_else(bad)?;
    let management_token = text_of(data, "managementToken").ok_or_else(bad)?;
    if management_token.is_empty()
        || management_token.len() > 2048
        || management_token
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(bad());
    }
    Ok(Receipt {
        id: present_text(data, "id", 200).ok_or_else(bad)?,
        number: present_text(data, "number", 200).ok_or_else(bad)?,
        version,
        state: state.to_owned(),
        hotel_id: property_id.to_owned(),
        hotel_name: present_text(hotel, "name", 500).ok_or_else(bad)?,
        guest_name: guest.name.clone(),
        guest_email: guest.email.clone(),
        currency: "THB".to_owned(),
        total: amount_of(data, "total").ok_or_else(bad)?,
        payment_state: payment_state.to_owned(),
        management_token: management_token.to_owned(),
        checkout_url,
        attempt_token,
        expires_at,
        refund_state,
    })
}

pub fn payment_of(
    data: &Value,
    attempt: &str,
    property_id: Option<&str>,
) -> Result<Option<PaymentStatus>, CustomerError> {
    let bad = bad_response;
    let hotel = data.get("hotel").ok_or_else(bad)?;
    let hotel_id = present_text(hotel, "id", 200).ok_or_else(bad)?;
    if property_id.is_some_and(|want| want != hotel_id) {
        return Ok(None);
    }
    let attempt_token = text_of(data, "attemptToken").ok_or_else(bad)?;
    if attempt_token != attempt {
        return Err(bad());
    }
    let state = text_of(data, "state").ok_or_else(bad)?;
    if ![
        "confirmed",
        "payment_pending",
        "expired",
        "refund_review",
        "cancelled",
    ]
    .contains(&state)
    {
        return Err(bad());
    }
    let payment_state = text_of(data, "paymentState").ok_or_else(bad)?;
    if !["received", "pay_at_hotel"].contains(&payment_state) {
        return Err(bad());
    }
    let checkout_url = match data.get("checkoutUrl") {
        None | Some(Value::Null) => None,
        Some(Value::String(url)) if checkout_url_ok(url) => Some(url.clone()),
        Some(_) => return Err(bad()),
    };
    let management_token = match data.get("managementToken") {
        None | Some(Value::Null) => None,
        Some(Value::String(text))
            if !text.is_empty()
                && text.len() <= 2048
                && !text.chars().any(|ch| ch.is_whitespace() || ch.is_control()) =>
        {
            Some(text.clone())
        }
        Some(_) => return Err(bad()),
    };
    let refund_state = match data.get("refundState") {
        None | Some(Value::Null) => None,
        Some(Value::String(text))
            if !text.is_empty()
                && text.len() <= 64
                && !text.chars().any(char::is_control) =>
        {
            Some(text.clone())
        }
        Some(_) => return Err(bad()),
    };
    let expires_at = data
        .get("expiresAt")
        .and_then(Value::as_i64)
        .filter(|value| (1..=MAX_SAFE).contains(value))
        .ok_or_else(bad)?;
    Ok(Some(PaymentStatus {
        number: present_text(data, "number", 200).ok_or_else(bad)?,
        state: state.to_owned(),
        payment_state: payment_state.to_owned(),
        hotel_id,
        hotel_name: present_text(hotel, "name", 500).ok_or_else(bad)?,
        checkout_url,
        management_token,
        refund_state,
        attempt_token: attempt_token.to_owned(),
        expires_at,
    }))
}

fn opt_text(value: &Value, field: &str, max: usize) -> Result<String, CustomerError> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(_) => present_text(value, field, max).ok_or_else(bad_response),
    }
}

fn opt_list<'a>(value: &'a Value, field: &str, max: usize) -> Result<Vec<&'a Value>, CustomerError> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(raw) => {
            let rows = raw.as_array().ok_or_else(bad_response)?;
            if rows.len() > max {
                return Err(bad_response());
            }
            Ok(rows.iter().collect())
        }
    }
}

pub fn change_draft_error(
    booking: &ManagedBooking,
    room: &ManagedRoom,
    draft: &ChangeItemDraft,
) -> Option<String> {
    if draft.stay_id != room.id {
        return Some("Select the current booking rooms again.".to_owned());
    }
    let Some(arrival) = date_days(&draft.arrival) else {
        return Some("Choose a valid check-in date.".to_owned());
    };
    let Some(departure) = date_days(&draft.departure) else {
        return Some("Choose a valid check-out date.".to_owned());
    };
    if !booking.purchases_new_work {
        let (Some(orig_arrival), Some(orig_departure)) =
            (date_days(&room.arrival), date_days(&room.departure))
        else {
            return Some("Select the current booking rooms again.".to_owned());
        };
        if arrival < orig_arrival || departure > orig_departure {
            return Some(
                "Without a new purchase you can only shorten this stay between its contracted dates."
                    .to_owned(),
            );
        }
        if draft.rate_id != room.rate_id {
            return Some("Without a new purchase the room rate cannot change.".to_owned());
        }
    } else if !booking
        .editable_rates
        .iter()
        .any(|rate| rate.id == draft.rate_id && rate.type_id == draft.type_id)
    {
        return Some("Choose a room and rate from the rates offered for this booking.".to_owned());
    }
    if departure <= arrival {
        return Some("Check-out must be after check-in.".to_owned());
    }
    if !(1..=50).contains(&draft.adults)
        || draft.child_ages.len() > 20
        || draft.child_ages.iter().any(|age| !(0..=17).contains(age))
        || draft.type_id.is_empty()
        || draft.rate_id.is_empty()
    {
        return Some("Review the room details, then try again.".to_owned());
    }
    None
}

pub fn change_receipt_ok(booking: &ManagedBooking, receipt: &ChangeReceipt) -> bool {
    receipt.id == booking.id && receipt.number == booking.number && !receipt.state.is_empty()
}

pub fn checkout_continuation(receipt: &ChangeReceipt, booking: &ManagedBooking) -> Option<String> {
    let attempt = receipt.attempt_token.as_ref()?;
    let pending = booking.pending_change.as_ref()?;
    (attempt == &pending.attempt_token)
        .then(|| receipt.checkout_url.clone())
        .flatten()
        .filter(|url| checkout_url_ok(url))
}

pub fn managed_of(data: &Value) -> Result<ManagedBooking, CustomerError> {
    let bad = bad_response;
    let hotel = data.get("hotel").ok_or_else(bad)?;
    let room_rows = data
        .get("rooms")
        .ok_or_else(bad)?
        .as_array()
        .ok_or_else(bad)?;
    if room_rows.len() > MAX_ROOMS {
        return Err(bad());
    }
    let mut rooms = Vec::new();
    for room in room_rows {
        let child_ages = match room.get("childAges") {
            None | Some(Value::Null) => Vec::new(),
            Some(raw) => {
                let rows = raw.as_array().ok_or_else(bad)?;
                if rows.len() > MAX_CHILD_AGES {
                    return Err(bad());
                }
                let mut ages = Vec::new();
                for age in rows {
                    let age = age.as_i64().ok_or_else(bad)?;
                    if !(0..=17).contains(&age) {
                        return Err(bad());
                    }
                    ages.push(age);
                }
                ages
            }
        };
        let adults = match room.get("adults") {
            None | Some(Value::Null) => 0,
            Some(raw) => {
                let adults = raw.as_i64().ok_or_else(bad)?;
                if !(0..=50).contains(&adults) {
                    return Err(bad());
                }
                adults
            }
        };
        let nights_total = match room.get("nights") {
            None | Some(Value::Null) => 0,
            Some(raw) => {
                let rows = raw.as_array().ok_or_else(bad)?;
                if rows.len() > MAX_NIGHTS {
                    return Err(bad());
                }
                let mut total = 0i64;
                for night in rows {
                    total = total
                        .checked_add(amount_of(night, "total").ok_or_else(bad)?)
                        .ok_or_else(bad)?;
                }
                total
            }
        };
        let policy_text = match room.get("policy") {
            None | Some(Value::Null) => None,
            Some(policy) if policy.is_object() => {
                present_text(policy, "text", 2000).or_else(|| text_of(policy, "text").map(str::to_owned)).filter(|text| !text.chars().any(char::is_control) && text.chars().count() <= 2000)
            }
            Some(_) => return Err(bad()),
        };
        let room = ManagedRoom {
            id: present_text(room, "id", 200).ok_or_else(bad)?,
            room_name: present_text(room, "roomName", 500).ok_or_else(bad)?,
            arrival: present_text(room, "arrival", 32).ok_or_else(bad)?,
            departure: present_text(room, "departure", 32).ok_or_else(bad)?,
            state: present_text(room, "state", 64).ok_or_else(bad)?,
            type_id: opt_text(room, "typeId", 200)?,
            rate_id: opt_text(room, "rateId", 200)?,
            adults,
            child_ages,
            nights_total,
            policy_text,
        };
        if rooms.iter().any(|seen: &ManagedRoom| seen.id == room.id) {
            return Err(bad());
        }
        rooms.push(room);
    }
    let (new_work, settle_existing, history_flag) = match data.get("purchases") {
        None | Some(Value::Null) => (false, false, false),
        Some(raw) if raw.is_object() => {
            let flag = |key: &str| -> Result<bool, CustomerError> {
                match raw.get(key) {
                    None | Some(Value::Null) => Ok(false),
                    Some(Value::Bool(value)) => Ok(*value),
                    Some(_) => Err(bad()),
                }
            };
            (
                flag("newWork")?,
                flag("settleExisting")?,
                flag("history")?,
            )
        }
        Some(_) => return Err(bad()),
    };
    let mut editable_rates = Vec::new();
    for row in opt_list(data, "editableRates", MAX_ROOMS)? {
        let rate = EditableRate {
            id: present_text(row, "id", 200).ok_or_else(bad)?,
            type_id: present_text(row, "typeId", 200).ok_or_else(bad)?,
            name: present_text(row, "name", 500).ok_or_else(bad)?,
            room_name: present_text(row, "roomName", 500).ok_or_else(bad)?,
        };
        if editable_rates
            .iter()
            .any(|seen: &EditableRate| seen.id == rate.id)
        {
            return Err(bad());
        }
        editable_rates.push(rate);
    }
    let mut refunds = Vec::new();
    for row in opt_list(data, "refunds", 100)? {
        refunds.push(ManageRefund {
            id: present_text(row, "id", 200).ok_or_else(bad)?,
            amount_minor: amount_of(row, "amount_minor").ok_or_else(bad)?,
            state: present_text(row, "state", 64).ok_or_else(bad)?,
            reason: text_of(row, "reason")
                .filter(|reason| {
                    reason.chars().count() <= 2000 && !reason.chars().any(char::is_control)
                })
                .map(str::to_owned)
                .ok_or_else(bad)?,
        });
    }
    let mut documents = Vec::new();
    for row in opt_list(data, "documents", 100)? {
        let created_at = row
            .get("created_at")
            .or_else(|| row.get("createdAt"))
            .and_then(Value::as_i64)
            .filter(|at| *at >= 0)
            .ok_or_else(bad)?;
        documents.push(ManageDocument {
            id: present_text(row, "id", 200).ok_or_else(bad)?,
            kind: present_text(row, "kind", 64).ok_or_else(bad)?,
            created_at,
        });
    }
    let mut history = Vec::new();
    for row in opt_list(data, "history", 365)? {
        history.push(ManageHistory {
            at: row
                .get("at")
                .and_then(Value::as_i64)
                .filter(|at| *at >= 0)
                .ok_or_else(bad)?,
            action: present_text(row, "action", 500).ok_or_else(bad)?,
        });
    }
    let due_at_hotel = match data.get("dueAtHotel") {
        None | Some(Value::Null) => None,
        Some(_) => Some(amount_of(data, "dueAtHotel").ok_or_else(bad)?),
    };
    let pending_change = match data.get("pendingChange") {
        None | Some(Value::Null) => None,
        Some(raw) if raw.is_object() => Some(PendingChange {
            attempt_token: present_text(raw, "attemptToken", 500).ok_or_else(bad)?,
            expires_at: raw
                .get("expiresAt")
                .and_then(Value::as_i64)
                .filter(|at| *at >= 0)
                .ok_or_else(bad)?,
        }),
        Some(_) => return Err(bad()),
    };
    Ok(ManagedBooking {
        id: present_text(data, "id", 200).ok_or_else(bad)?,
        number: present_text(data, "number", 200).ok_or_else(bad)?,
        state: present_text(data, "state", 64).ok_or_else(bad)?,
        hotel_name: present_text(hotel, "name", 500).ok_or_else(bad)?,
        hotel_address: opt_text(hotel, "address", 1000)?,
        hotel_contact_email: opt_text(hotel, "contactEmail", 500)?,
        hotel_contact_phone: opt_text(hotel, "contactPhone", 200)?,
        guest_name: present_text(data.get("guest").ok_or_else(bad)?, "name", 500)
            .ok_or_else(bad)?,
        currency: present_text(data, "currency", 8).ok_or_else(bad)?,
        total: amount_of(data, "total").ok_or_else(bad)?,
        payment_state: present_text(data, "paymentState", 64).ok_or_else(bad)?,
        rooms,
        purchases_new_work: new_work,
        purchases_settle_existing: settle_existing,
        purchases_history: history_flag,
        editable_rates,
        refunds,
        documents,
        history,
        due_at_hotel,
        pending_change,
    })
}

pub fn change_quote_of(data: &Value) -> Result<ChangeQuote, CustomerError> {
    let bad = bad_response;
    let token = text_of(data, "token")
        .filter(|token| !token.is_empty() && token.chars().count() <= 100_000)
        .ok_or_else(bad)?;
    let proposal = data.get("proposal").ok_or_else(bad)?;
    let item_rows = proposal
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if item_rows.is_empty() || item_rows.len() > MAX_ROOMS {
        return Err(bad());
    }
    let mut items = Vec::new();
    for row in item_rows {
        let quote_total = match row.get("quote") {
            None | Some(Value::Null) => None,
            Some(quote) if quote.is_object() => Some(amount_of(quote, "total").ok_or_else(bad)?),
            Some(_) => return Err(bad()),
        };
        let item = ChangeQuoteItem {
            stay_id: present_text(row, "stayId", 200).ok_or_else(bad)?,
            old_total: amount_of(row, "oldTotal").ok_or_else(bad)?,
            new_total: amount_of(row, "newTotal").ok_or_else(bad)?,
            fee: amount_of(row, "fee").ok_or_else(bad)?,
            due_at_hotel: amount_of(row, "dueAtHotel").ok_or_else(bad)?,
            due_now: amount_of(row, "dueNow").ok_or_else(bad)?,
            refund: amount_of(row, "refund").ok_or_else(bad)?,
            quote_total,
        };
        if items
            .iter()
            .any(|seen: &ChangeQuoteItem| seen.stay_id == item.stay_id)
        {
            return Err(bad());
        }
        items.push(item);
    }
    let amount = |key: &str| amount_of(proposal, key).ok_or_else(bad);
    let fee = amount("fee")?;
    let due_now = amount("dueNow")?;
    let refund = amount("refund")?;
    let item_due_now = items
        .iter()
        .try_fold(0i64, |acc, item| acc.checked_add(item.due_now))
        .ok_or_else(bad)?;
    let item_refund = items
        .iter()
        .try_fold(0i64, |acc, item| acc.checked_add(item.refund))
        .ok_or_else(bad)?;
    let item_fee = items
        .iter()
        .try_fold(0i64, |acc, item| acc.checked_add(item.fee))
        .ok_or_else(bad)?;
    if item_due_now != due_now || item_refund != refund || item_fee != fee {
        return Err(bad());
    }
    Ok(ChangeQuote {
        token: token.to_owned(),
        items,
        fee,
        due_now,
        refund,
    })
}

pub fn change_receipt_of(data: &Value) -> Result<ChangeReceipt, CustomerError> {
    let bad = bad_response;
    let checkout_url = match data.get("checkoutUrl") {
        None | Some(Value::Null) => None,
        Some(raw) => {
            let url = raw.as_str().ok_or_else(bad)?;
            if !checkout_url_ok(url) {
                return Err(bad());
            }
            Some(url.to_owned())
        }
    };
    let attempt_token = match data.get("attemptToken") {
        None | Some(Value::Null) => None,
        Some(_) => Some(present_text(data, "attemptToken", 500).ok_or_else(bad)?),
    };
    Ok(ChangeReceipt {
        id: present_text(data, "id", 200).ok_or_else(bad)?,
        number: present_text(data, "number", 200).ok_or_else(bad)?,
        state: present_text(data, "state", 64).ok_or_else(bad)?,
        checkout_url,
        attempt_token,
    })
}

pub fn guest_document_of(data: &Value) -> Result<GuestDocument, CustomerError> {
    let bad = bad_response;
    let entry_rows = data
        .get("entries")
        .ok_or_else(bad)?
        .as_array()
        .ok_or_else(bad)?;
    if entry_rows.len() > MAX_NIGHTS {
        return Err(bad());
    }
    let mut entries = Vec::new();
    for row in entry_rows {
        entries.push(GuestDocumentEntry {
            date: present_text(row, "date", 64).ok_or_else(bad)?,
            description: text_of(row, "description")
                .filter(|text| {
                    text.chars().count() <= 2000 && !text.chars().any(char::is_control)
                })
                .map(str::to_owned)
                .ok_or_else(bad)?,
            net: amount_of(row, "net").ok_or_else(bad)?,
            service: amount_of(row, "service").ok_or_else(bad)?,
            tax: amount_of(row, "tax").ok_or_else(bad)?,
            total: amount_of(row, "total").ok_or_else(bad)?,
        });
    }
    Ok(GuestDocument {
        number: present_text(data, "number", 200).ok_or_else(bad)?,
        kind: present_text(data, "kind", 64).ok_or_else(bad)?,
        issued_at: data
            .get("issuedAt")
            .and_then(Value::as_i64)
            .filter(|at| *at >= 0)
            .ok_or_else(bad)?,
        date: present_text(data, "date", 64).ok_or_else(bad)?,
        hotel: present_text(data, "hotel", 500).ok_or_else(bad)?,
        currency: present_text(data, "currency", 8).ok_or_else(bad)?,
        guest: present_text(data, "guest", 500).ok_or_else(bad)?,
        guest_account: present_text(data, "guestAccount", 500).ok_or_else(bad)?,
        amount: amount_of(data, "amount").ok_or_else(bad)?,
        due_at_issue: amount_of(data, "dueAtIssue").ok_or_else(bad)?,
        entries,
    })
}

pub trait BookingPort: Send + Sync {
    fn catalog<'a>(&'a self) -> Fut<'a, Vec<Hotel>>;
    fn availability<'a>(
        &'a self,
        search: &'a SearchInput,
        property_id: Option<&'a str>,
    ) -> Fut<'a, Vec<OfferGroup>>;
    fn quote<'a>(&'a self, property_id: &'a str, rooms: &'a [RoomSelection]) -> Fut<'a, Quoted>;
    fn reserve<'a>(
        &'a self,
        property_id: &'a str,
        quote_token: &'a str,
        guest: &'a GuestInput,
        notes: &'a str,
        key: &'a str,
    ) -> Fut<'a, Receipt>;
    fn manage<'a>(&'a self, token: &'a str) -> Fut<'a, ManagedBooking>;
    fn recover<'a>(&'a self, number: &'a str, email: &'a str) -> Fut<'a, ()>;
    fn payment_status<'a>(
        &'a self,
        attempt: &'a str,
        property_id: Option<&'a str>,
    ) -> Fut<'a, Option<PaymentStatus>> {
        let _ = (attempt, property_id);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Booking payment status is not available for this booking.".into(),
            ))
        })
    }
    fn change_quote<'a>(
        &'a self,
        token: &'a str,
        items: &'a [ChangeItemDraft],
    ) -> Fut<'a, ChangeQuote> {
        let _ = (token, items);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Booking changes are not available for this booking.".into(),
            ))
        })
    }
    fn cancel_quote<'a>(&'a self, token: &'a str, stay_ids: &'a [String]) -> Fut<'a, ChangeQuote> {
        let _ = (token, stay_ids);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Booking changes are not available for this booking.".into(),
            ))
        })
    }
    fn change_confirm<'a>(
        &'a self,
        token: &'a str,
        proposal_token: &'a str,
        key: &'a str,
    ) -> Fut<'a, ChangeReceipt> {
        let _ = (token, proposal_token, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Booking changes are not available for this booking.".into(),
            ))
        })
    }
    fn cancel_confirm<'a>(
        &'a self,
        token: &'a str,
        proposal_token: &'a str,
        key: &'a str,
    ) -> Fut<'a, ChangeReceipt> {
        let _ = (token, proposal_token, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Booking changes are not available for this booking.".into(),
            ))
        })
    }
    fn document<'a>(&'a self, token: &'a str, document_id: &'a str) -> Fut<'a, GuestDocument> {
        let _ = (token, document_id);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Booking documents are not available for this booking.".into(),
            ))
        })
    }
}

fn data_of(body: &str) -> Result<Value, CustomerError> {
    data_envelope(body).map_err(CustomerError::Unavailable)
}

pub struct HttpBookingPort<T: Transport> {
    base: String,
    slug: String,
    origin: String,
    headers: Vec<(String, String)>,
    transport: T,
}

impl<T: Transport> HttpBookingPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        origin: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Result<Self, CustomerError> {
        let base = base_url.into().trim_end_matches('/').to_owned();
        let slug = holding_slug.into();
        let origin = origin.into();
        if base.is_empty() {
            return Err(invalid("booking base URL is required"));
        }
        if slug.is_empty() {
            return Err(invalid("holding slug is required"));
        }
        if !valid_origin(&origin) {
            return Err(invalid("booking origin is required"));
        }
        Ok(Self {
            base,
            slug,
            origin,
            headers,
            transport,
        })
    }

    fn url(&self, action: &str) -> String {
        erpx_client::wire::booking::url(&self.base, &self.slug, action)
    }

    fn public_headers(&self) -> Vec<(String, String)> {
        let mut blocked = vec![
            "cookie",
            "authorization",
            "origin",
            "content-type",
            "idempotency-key",
        ];
        blocked.extend(CTX_HEADERS);
        erpx_client::wire::public_headers(&self.headers, &blocked)
    }

    fn get(&self, action: &str) -> Result<TransportResponse, CustomerError> {
        let reply = self
            .transport
            .get(&self.url(action), &self.public_headers())
            .map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post(
        &self,
        action: &str,
        body: &str,
        token: Option<&str>,
        key: Option<&str>,
    ) -> Result<TransportResponse, CustomerError> {
        let mut headers = self.public_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("origin".to_owned(), self.origin.clone()));
        if let Some(token) = token {
            headers.push(("authorization".to_owned(), format!("Bearer {token}")));
        }
        if let Some(key) = key {
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
        }
        let reply = self
            .transport
            .post(&self.url(action), &headers, body)
            .map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> BookingPort for HttpBookingPort<T> {
    fn catalog<'a>(&'a self) -> Fut<'a, Vec<Hotel>> {
        Box::pin(async move {
            let reply = self.get("catalog")?;
            let data = data_of(&reply.body)?;
            let bad = bad_response;
            let rows = data.as_array().ok_or_else(bad)?;
            if rows.len() > MAX_GROUPS {
                return Err(bad());
            }
            let mut hotels = Vec::new();
            for row in rows {
                let hotel = hotel_of(row).ok_or_else(bad)?;
                if hotels.iter().any(|seen: &Hotel| seen.id == hotel.id) {
                    return Err(bad());
                }
                hotels.push(hotel);
            }
            Ok(hotels)
        })
    }

    fn availability<'a>(
        &'a self,
        search: &'a SearchInput,
        property_id: Option<&'a str>,
    ) -> Fut<'a, Vec<OfferGroup>> {
        Box::pin(async move {
            validate_search(search)?;
            if let Some(property_id) = property_id {
                if !valid_property_id(property_id) {
                    return Err(invalid("property id is required"));
                }
            }
            let mut body = serde_json::json!({
                "search": {
                    "arrival": search.arrival,
                    "departure": search.departure,
                    "adults": search.adults,
                    "childAges": search.child_ages,
                    "quantity": search.quantity
                }
            });
            if let Some(property_id) = property_id {
                body["propertyId"] = Value::String(property_id.to_owned());
            }
            let reply = self.post("availability", &body.to_string(), None, None)?;
            offers_of(&data_of(&reply.body)?)
        })
    }

    fn quote<'a>(&'a self, property_id: &'a str, rooms: &'a [RoomSelection]) -> Fut<'a, Quoted> {
        Box::pin(async move {
            if !valid_property_id(property_id) {
                return Err(invalid("property id is required"));
            }
            if rooms.is_empty() || rooms.len() > 10 {
                return Err(invalid("Choose between 1 and 10 room selections."));
            }
            for room in rooms {
                let selection = SearchInput {
                    arrival: room.arrival.clone(),
                    departure: room.departure.clone(),
                    adults: room.adults,
                    child_ages: room.child_ages.clone(),
                    quantity: room.quantity,
                };
                validate_search(&selection)?;
                if room.type_id.is_empty()
                    || room.type_id.chars().count() > 128
                    || room.rate_id.is_empty()
                    || room.rate_id.chars().count() > 128
                    || room.quantity < 1
                {
                    return Err(invalid("Choose a room and rate to continue."));
                }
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
            let reply = self.post("quote", &body.to_string(), None, None)?;
            let quoted = quoted_of(&data_of(&reply.body)?)?;
            if quoted.quote.property_id != property_id {
                return Err(bad_response());
            }
            Ok(quoted)
        })
    }

    fn reserve<'a>(
        &'a self,
        property_id: &'a str,
        quote_token: &'a str,
        guest: &'a GuestInput,
        notes: &'a str,
        key: &'a str,
    ) -> Fut<'a, Receipt> {
        Box::pin(async move {
            if !valid_property_id(property_id) {
                return Err(invalid("property id is required"));
            }
            if quote_token.is_empty() || quote_token.chars().count() > 100_000 {
                return Err(invalid("Review the original quote before reserving."));
            }
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let guest = validate_guest(guest)?;
            if notes.trim().chars().count() > 2000 {
                return Err(invalid("Special requests must be at most 2000 characters."));
            }
            let body = serde_json::json!({
                "propertyId": property_id,
                "quoteToken": quote_token,
                "guest": {
                    "name": guest.name,
                    "email": guest.email,
                    "phone": guest.phone
                },
                "notes": notes.trim()
            });
            let reply = self.post("reservations", &body.to_string(), None, Some(key))?;
            receipt_of(&data_of(&reply.body)?, property_id, &guest)
        })
    }

    fn manage<'a>(&'a self, token: &'a str) -> Fut<'a, ManagedBooking> {
        Box::pin(async move {
            if !valid_token(token) {
                return Err(invalid("Enter the private booking link token."));
            }
            let reply = self.post("manage", "{}", Some(token), None)?;
            managed_of(&data_of(&reply.body)?)
        })
    }

    fn recover<'a>(&'a self, number: &'a str, email: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            let number = number.trim().to_owned();
            let email = email.trim().to_owned();
            if number.is_empty() || number.chars().count() > 100 {
                return Err(invalid("Enter the confirmation number."));
            }
            if email.is_empty() || email.chars().count() > 254 {
                return Err(invalid("Enter the booking email address."));
            }
            let body = serde_json::json!({ "number": number, "email": email });
            self.post("recover", &body.to_string(), None, None)?;
            Ok(())
        })
    }

    fn payment_status<'a>(
        &'a self,
        attempt: &'a str,
        property_id: Option<&'a str>,
    ) -> Fut<'a, Option<PaymentStatus>> {
        Box::pin(async move {
            if !valid_token(attempt) {
                return Err(invalid("invalid booking payment link"));
            }
            if let Some(property_id) = property_id {
                if !valid_property_id(property_id) {
                    return Err(invalid("property id is required"));
                }
            }
            let action = format!("reservations?attempt={}", escape(attempt));
            let reply = self
                .transport
                .get(&self.url(&action), &self.public_headers())
                .map_err(CustomerError::Unavailable)?;
            if reply.status == 404 {
                return Ok(None);
            }
            if !(200..300).contains(&reply.status) {
                return Err(map_status(reply.status, &reply.body));
            }
            payment_of(&data_of(&reply.body)?, attempt, property_id)
        })
    }

    fn change_quote<'a>(
        &'a self,
        token: &'a str,
        items: &'a [ChangeItemDraft],
    ) -> Fut<'a, ChangeQuote> {
        Box::pin(async move {
            if !valid_token(token) {
                return Err(invalid("Enter the private booking link token."));
            }
            let body = change_items_body(items)?;
            let reply = self.post("change-quote", &body, Some(token), None)?;
            change_quote_of(&data_of(&reply.body)?)
        })
    }

    fn cancel_quote<'a>(&'a self, token: &'a str, stay_ids: &'a [String]) -> Fut<'a, ChangeQuote> {
        Box::pin(async move {
            if !valid_token(token) {
                return Err(invalid("Enter the private booking link token."));
            }
            let body = cancel_items_body(stay_ids)?;
            let reply = self.post("cancel-quote", &body, Some(token), None)?;
            change_quote_of(&data_of(&reply.body)?)
        })
    }

    fn change_confirm<'a>(
        &'a self,
        token: &'a str,
        proposal_token: &'a str,
        key: &'a str,
    ) -> Fut<'a, ChangeReceipt> {
        Box::pin(async move {
            let body = confirm_body(token, proposal_token, key)?;
            let reply = self.post("change-confirm", &body, Some(token), Some(key))?;
            change_receipt_of(&data_of(&reply.body)?)
        })
    }

    fn cancel_confirm<'a>(
        &'a self,
        token: &'a str,
        proposal_token: &'a str,
        key: &'a str,
    ) -> Fut<'a, ChangeReceipt> {
        Box::pin(async move {
            let body = confirm_body(token, proposal_token, key)?;
            let reply = self.post("cancel-confirm", &body, Some(token), Some(key))?;
            change_receipt_of(&data_of(&reply.body)?)
        })
    }

    fn document<'a>(&'a self, token: &'a str, document_id: &'a str) -> Fut<'a, GuestDocument> {
        Box::pin(async move {
            if !valid_token(token) {
                return Err(invalid("Enter the private booking link token."));
            }
            if document_id.is_empty() || document_id.chars().count() > 128 {
                return Err(invalid("Select a document from this booking."));
            }
            let body = serde_json::json!({ "id": document_id });
            let reply = self.post("document", &body.to_string(), Some(token), None)?;
            guest_document_of(&data_of(&reply.body)?)
        })
    }
}

fn valid_stay_ids(ids: &[String]) -> Result<(), CustomerError> {
    if ids.is_empty() || ids.len() > 20 {
        return Err(invalid("Choose each room once."));
    }
    for id in ids {
        if id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control) {
            return Err(invalid("Choose each room once."));
        }
    }
    for (index, id) in ids.iter().enumerate() {
        if ids[..index].contains(id) {
            return Err(invalid("Choose each room once."));
        }
    }
    Ok(())
}

fn change_items_body(items: &[ChangeItemDraft]) -> Result<String, CustomerError> {
    let ids: Vec<String> = items.iter().map(|item| item.stay_id.clone()).collect();
    valid_stay_ids(&ids)?;
    for item in items {
        if item.type_id.is_empty()
            || item.type_id.chars().count() > 200
            || item.rate_id.is_empty()
            || item.rate_id.chars().count() > 200
            || date_days(&item.arrival).is_none()
            || date_days(&item.departure).is_none()
            || !(1..=50).contains(&item.adults)
            || item.child_ages.len() > 20
            || item.child_ages.iter().any(|age| !(0..=17).contains(age))
        {
            return Err(invalid("Review the room details, then try again."));
        }
    }
    let rows: Vec<Value> = items
        .iter()
        .map(|item| {
            serde_json::json!({
                "stayId": item.stay_id,
                "room": {
                    "typeId": item.type_id,
                    "rateId": item.rate_id,
                    "arrival": item.arrival,
                    "departure": item.departure,
                    "adults": item.adults,
                    "childAges": item.child_ages,
                    "quantity": 1,
                },
            })
        })
        .collect();
    Ok(serde_json::json!({ "items": rows }).to_string())
}

fn cancel_items_body(stay_ids: &[String]) -> Result<String, CustomerError> {
    valid_stay_ids(stay_ids)?;
    let rows: Vec<Value> = stay_ids
        .iter()
        .map(|id| serde_json::json!({ "stayId": id }))
        .collect();
    Ok(serde_json::json!({ "items": rows }).to_string())
}

fn confirm_body(token: &str, proposal_token: &str, key: &str) -> Result<String, CustomerError> {
    if !valid_token(token) {
        return Err(invalid("Enter the private booking link token."));
    }
    if proposal_token.is_empty() || proposal_token.chars().count() > 100_000 {
        return Err(invalid("Review a new proposal before confirming."));
    }
    if !valid_command_key(key) {
        return Err(invalid("Secure request key is unavailable. Reload the page, then try again."));
    }
    Ok(serde_json::json!({ "proposalToken": proposal_token }).to_string())
}

pub fn mint_reservation_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!(
        "{}-{}-4{}-a{}-{}",
        &nonce[0..8],
        &nonce[8..12],
        &nonce[13..16],
        &nonce[17..20],
        &nonce[20..32]
    );
    valid_command_key(&key).then_some(key)
}

pub fn booking_error_line(error: &CustomerError) -> String {
    match error {
        CustomerError::Unauthorized => "That booking link is invalid or has expired.".to_owned(),
        CustomerError::NotFound => "That hotel or booking was not found.".to_owned(),
        CustomerError::Conflict(message) => message.clone(),
        CustomerError::Unavailable(message) => message.clone(),
        CustomerError::Invalid(message) => message.clone(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SearchIntent {
    search: SearchInput,
    property_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct QuoteIntent {
    property_id: String,
    rooms: Vec<RoomSelection>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReserveIntent {
    property_id: String,
    quote_token: String,
    guest: GuestInput,
    notes: String,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RecoverIntent {
    number: String,
    email: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ManageKind {
    Change,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ManageEdit {
    kind: ManageKind,
    drafts: Vec<ChangeItemDraft>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ManageQuoteIntent {
    kind: ManageKind,
    token: String,
    drafts: Vec<ChangeItemDraft>,
}

#[derive(Clone, PartialEq, Eq)]
struct ManagePending {
    kind: ManageKind,
    proposal_token: String,
    key: String,
    refund: i64,
    booking_id: String,
    booking_number: String,
    token: String,
    receipt: Option<ChangeReceipt>,
}

impl std::fmt::Debug for ManagePending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ManagePending")
            .field("kind", &self.kind)
            .field("proposal_token", &"***")
            .field("key", &"***")
            .field("token", &"***")
            .field("receipt", &self.receipt)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ManageOutcome {
    receipt: ChangeReceipt,
    booking: ManagedBooking,
    refund: i64,
}

fn days_text(days: i64) -> String {
    crate::tickets::format_day(days.saturating_mul(86_400_000))
}

fn current_booking(
    confirm: &Option<Option<Result<ManageOutcome, CustomerError>>>,
    manage: &Option<Option<Result<ManagedBooking, CustomerError>>>,
) -> Option<ManagedBooking> {
    match confirm {
        Some(Some(Ok(outcome))) => Some(outcome.booking.clone()),
        _ => match manage {
            Some(Some(Ok(booking))) => Some(booking.clone()),
            _ => None,
        },
    }
}

fn room_name_of<'a>(booking: &'a ManagedBooking, stay_id: &str) -> &'a str {
    booking
        .rooms
        .iter()
        .find(|room| room.id == stay_id)
        .map(|room| room.room_name.as_str())
        .unwrap_or("Room")
}

fn quote_item_label(kind: ManageKind, item: &ChangeQuoteItem, booking: &ManagedBooking) -> String {
    match (kind, item.quote_total) {
        (ManageKind::Change, Some(total)) => format!(
            "{} · {}",
            room_name_of(booking, &item.stay_id),
            money_text(&booking.currency, total)
        ),
        _ => format!(
            "Cancel room · {}",
            money_text(&booking.currency, item.old_total)
        ),
    }
}

fn refund_label(state: &str) -> &'static str {
    match state {
        "requested" => "Awaiting independent approval",
        "requires_action" => "Waiting for bank details",
        "processing" => "Refund in progress",
        "succeeded" => "Refund completed",
        "failed" => "Refund failed; hotel review required",
        _ => "Refund approved",
    }
}

fn receipt_title(state: &str) -> String {
    match state {
        "payment_pending" => "Waiting for payment".to_owned(),
        "confirmed" => "Booking confirmed".to_owned(),
        "expired" => "Payment period expired".to_owned(),
        "refund_review" => "Payment needs review".to_owned(),
        _ => "Booking cancelled".to_owned(),
    }
}

fn receipt_note(receipt: &Receipt) -> String {
    match receipt.state.as_str() {
        "payment_pending" => {
            "Your room is held for 30 minutes. Complete payment in Stripe Checkout.".to_owned()
        }
        "confirmed" if receipt.payment_state == "received" => {
            "Payment confirmed. A confirmation email is on the way.".to_owned()
        }
        "confirmed" => "Your room is reserved. Pay the balance at the hotel.".to_owned(),
        _ => "The reservation is no longer held. Contact the hotel for help.".to_owned(),
    }
}

pub fn polls(status: &PaymentStatus) -> bool {
    let pending_payment = matches!(status.state.as_str(), "payment_pending" | "expired");
    let pending_refund = (status.state == "refund_review" || status.refund_state.is_some())
        && status.refund_state.as_deref() != Some("succeeded");
    pending_payment || pending_refund
}

pub fn pin_ok(first: &PaymentStatus, next: &PaymentStatus) -> bool {
    first.number == next.number
        && first.hotel_id == next.hotel_id
        && first.attempt_token == next.attempt_token
}

pub fn manage_href(slug: &str, token: &str) -> String {
    format!("/book/{}/manage#token={}", escape(slug), escape(token))
}

fn pay_note(status: &PaymentStatus) -> &'static str {
    match status.state.as_str() {
        "payment_pending" => {
            "Your room is held for 30 minutes. Complete payment in Stripe Checkout."
        }
        "confirmed" if status.payment_state == "received" => {
            "Payment confirmed. A confirmation email and private management link are on the way."
        }
        "confirmed" => "Your room is reserved. Pay the balance at the hotel.",
        "refund_review" => {
            "The hold expired before payment confirmation. Finance will review a refund."
        }
        _ => "The reservation is no longer held.",
    }
}

async fn wait_ms(ms: u64) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = document::eval(&format!("await new Promise(r => setTimeout(r, {ms}))"))
            .join::<serde_json::Value>()
            .await;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let flag = Arc::new((
            std::sync::Mutex::new(false),
            std::sync::Mutex::new(None::<std::task::Waker>),
        ));
        let wake_done = flag.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            *wake_done.0.lock().expect("wait flag") = true;
            if let Some(waker) = wake_done.1.lock().expect("wait waker").as_ref() {
                waker.wake_by_ref();
            }
        });
        std::future::poll_fn(move |cx| {
            *flag.1.lock().expect("wait waker") = Some(cx.waker().clone());
            if *flag.0.lock().expect("wait flag") {
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        })
        .await;
    }
}

#[allow(non_snake_case)]
pub fn BookingPaymentRecord(
    port: Arc<dyn BookingPort>,
    holding_slug: String,
    attempt: String,
    property_id: Option<String>,
) -> Element {
    let first = port.clone();
    let want = attempt.clone();
    let prop = property_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        let prop = prop.clone();
        async move { p.payment_status(&want, prop.as_deref()).await }
    });
    let mut shown = use_signal(|| None::<PaymentStatus>);
    let mut poll_err = use_signal(|| None::<CustomerError>);
    let mut step = use_signal(|| 0u64);
    let mut done = use_signal(|| 0u64);
    let poll_port = port.clone();
    let poll_attempt = attempt.clone();
    let poll_prop = property_id.clone();
    let poll = use_resource(move || {
        let p = poll_port.clone();
        let poll_attempt = poll_attempt.clone();
        let poll_prop = poll_prop.clone();
        async move {
            if step.read().clone() == 0 {
                None
            } else {
                wait_ms(5000).await;
                Some(p.payment_status(&poll_attempt, poll_prop.as_deref()).await)
            }
        }
    });
    use_effect(move || {
        let got_record = record.read();
        if shown.read().is_none() {
            if let Some(Ok(Some(found))) = (*got_record).as_ref() {
                shown.set(Some(found.clone()));
            }
        }
        let Some(cur) = shown.read().clone() else {
            return;
        };
        let now = step.read().clone();
        let got_poll = poll.read();
        match (*got_poll).as_ref() {
            Some(Some(Ok(Some(next)))) if now != 0 && done.read().clone() != now => {
                done.set(now);
                if pin_ok(&cur, next) {
                    shown.set(Some(next.clone()));
                    poll_err.set(None);
                } else {
                    poll_err.set(Some(CustomerError::Unavailable(
                        "Payment status unavailable".to_owned(),
                    )));
                }
                let latest = shown.read().clone().unwrap_or(cur);
                if polls(&latest) {
                    step.set(now + 1);
                    let mut r = poll;
                    r.restart();
                }
            }
            Some(Some(Ok(None))) if now != 0 && done.read().clone() != now => {
                done.set(now);
                let error = CustomerError::Unavailable("Payment status unavailable".to_owned());
                poll_err.set(Some(error));
                if polls(&cur) {
                    step.set(now + 1);
                    let mut r = poll;
                    r.restart();
                }
            }
            Some(Some(Err(error))) if now != 0 && done.read().clone() != now => {
                done.set(now);
                let error = error.clone();
                let retry = !matches!(error, CustomerError::Unauthorized);
                poll_err.set(Some(error));
                if polls(&cur) && retry {
                    step.set(now + 1);
                    let mut r = poll;
                    r.restart();
                }
            }
            _ => {
                if now == 0 && polls(&cur) {
                    step.set(1);
                    let mut r = poll;
                    r.restart();
                }
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_poll = Callback::new(move |_: ()| {
        poll_err.set(None);
        let now = step.read().clone();
        step.set(now + 1);
        let mut r = poll;
        r.restart();
    });
    let shown_now = shown.read().clone();
    let poll_err_now = poll_err.read().clone();
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            div { class: "cus-head",
                p { class: "cus-eyebrow", "Customer · {holding_slug}" }
                h1 { class: "cus-title", "Booking payment" }
            }
            section { class: "cus-card", aria_label: "Booking payment",
                match (*got).as_ref() {
                    None => rsx! { p { class: "cus-muted", role: "status", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        div { class: "cus-load-error", role: "alert",
                            p { class: "cus-error", "{booking_error_line(error)}" }
                            button {
                                class: "cus-btn cus-btn-ghost",
                                onclick: move |_| retry.call(()),
                                "Try again"
                            }
                        }
                    },
                    Some(Ok(None)) => rsx! {
                        div { class: "cus-empty",
                            p { class: "cus-empty-title", "Booking payment not found" }
                            p { class: "cus-muted", "It may belong to another workspace, or it may no longer exist." }
                        }
                    },
                    Some(Ok(Some(_))) => rsx! {
                        if let Some(status) = &shown_now {
                            h2 { class: "cus-h2", "{receipt_title(&status.state)} · {status.number}" }
                            p { class: "cus-muted", "{pay_note(status)}" }
                            dl { class: "cus-fields",
                                div { class: "cus-field", dt { "Booking" } dd { "{status.number}" } }
                                div { class: "cus-field", dt { "Hotel" } dd { "{status.hotel_name}" } }
                                div { class: "cus-field", dt { "Payment" } dd { "{status.state} · {status.payment_state}" } }
                                if let Some(refund) = &status.refund_state {
                                    div { class: "cus-field", dt { "Refund" } dd { "{refund}" } }
                                }
                            }
                            if status.state == "payment_pending" {
                                if let Some(url) = &status.checkout_url {
                                    if checkout_url_ok(url) {
                                        a { class: "cus-btn", href: "{url}", "Continue to secure payment" }
                                    }
                                }
                            }
                            if let Some(token) = &status.management_token {
                                if !token.is_empty() {
                                    a { class: "cus-btn cus-btn-ghost", href: "{manage_href(&holding_slug, token)}", "Manage booking" }
                                }
                            }
                            if polls(status) && !matches!(poll_err_now, Some(CustomerError::Unauthorized)) {
                                p { class: "cus-muted", role: "status", "Checking again automatically…" }
                            }
                        } else {
                            p { class: "cus-muted", role: "status", "Loading…" }
                        }
                        if let Some(error) = &poll_err_now {
                            p { class: "cus-error", role: "alert", "{booking_error_line(error)}" }
                            if matches!(error, CustomerError::Unauthorized) {
                                button {
                                    class: "cus-btn cus-btn-ghost",
                                    onclick: move |_| retry_poll.call(()),
                                    "Try again"
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BookingPanel(
    port: Arc<dyn BookingPort>,
    holding_slug: String,
    property_id: Option<String>,
) -> Element {
    let catalog_port = port.clone();
    let catalog_res = use_resource(move || {
        let p = catalog_port.clone();
        async move { p.catalog().await }
    });
    let mut step = use_signal(|| 0u8);
    let mut selected_hotel = use_signal(|| property_id.clone().unwrap_or_default());
    let mut arrival = use_signal(String::new);
    let mut departure = use_signal(String::new);
    let mut adults = use_signal(|| "2".to_owned());
    let mut children = use_signal(String::new);
    let mut quantity = use_signal(|| "1".to_owned());
    let mut rooms = use_signal(Vec::<RoomSelection>::new);
    let mut guest_name = use_signal(String::new);
    let mut guest_email = use_signal(String::new);
    let mut guest_phone = use_signal(String::new);
    let mut notes = use_signal(String::new);
    let mut agreed = use_signal(|| false);
    let mut local_error = use_signal(|| None::<String>);
    let mut search_intent = use_signal(|| None::<SearchIntent>);
    let search_port = port.clone();
    let search_res = use_resource(move || {
        let p = search_port.clone();
        async move {
            match search_intent.read().clone() {
                Some(intent) => Some(
                    p.availability(&intent.search, intent.property_id.as_deref())
                        .await,
                ),
                None => None,
            }
        }
    });
    let mut quote_intent = use_signal(|| None::<QuoteIntent>);
    let quote_port = port.clone();
    let quote_res = use_resource(move || {
        let p = quote_port.clone();
        async move {
            match quote_intent.read().clone() {
                Some(intent) => Some(p.quote(&intent.property_id, &intent.rooms).await),
                None => None,
            }
        }
    });
    let mut reserve_intent = use_signal(|| None::<ReserveIntent>);
    let mut reserve_pending = use_signal(|| None::<ReserveIntent>);
    let reserve_port = port.clone();
    let reserve_res = use_resource(move || {
        let p = reserve_port.clone();
        async move {
            match reserve_intent.read().clone() {
                Some(intent) => Some(
                    p.reserve(
                        &intent.property_id,
                        &intent.quote_token,
                        &intent.guest,
                        &intent.notes,
                        &intent.key,
                    )
                    .await,
                ),
                None => None,
            }
        }
    });
    let mut manage_token = use_signal(String::new);
    let mut manage_intent = use_signal(|| None::<String>);
    let manage_port = port.clone();
    let manage_res = use_resource(move || {
        let p = manage_port.clone();
        async move {
            match manage_intent.read().clone() {
                Some(token) => Some(p.manage(&token).await),
                None => None,
            }
        }
    });
    let mut manage_selected = use_signal(Vec::<String>::new);
    let mut manage_edit = use_signal(|| None::<ManageEdit>);
    let mut manage_pending = use_signal(|| None::<ManagePending>);
    let mut manage_quote_intent = use_signal(|| None::<ManageQuoteIntent>);
    let quote_port = port.clone();
    let manage_quote_res = use_resource(move || {
        let p = quote_port.clone();
        async move {
            match manage_quote_intent.read().clone() {
                Some(intent) => Some(match intent.kind {
                    ManageKind::Change => {
                        p.change_quote(&intent.token, &intent.drafts).await
                    }
                    ManageKind::Cancel => {
                        let ids: Vec<String> =
                            intent.drafts.iter().map(|draft| draft.stay_id.clone()).collect();
                        p.cancel_quote(&intent.token, &ids).await
                    }
                }),
                None => None,
            }
        }
    });
    let mut manage_confirm_intent = use_signal(|| None::<ManagePending>);
    let confirm_port = port.clone();
    let mut confirm_pending = manage_pending;
    let confirm_manage = manage_res;
    let mut confirm_edit = manage_edit;
    let mut confirm_selected = manage_selected;
    let mut confirm_quote_intent = manage_quote_intent;
    let manage_confirm_res = use_resource(move || {
        let p = confirm_port.clone();
        async move {
            let Some(intent) = manage_confirm_intent.read().clone() else {
                return None;
            };
            let receipt = match intent.receipt.clone() {
                Some(receipt) => receipt,
                None => {
                    let called = match intent.kind {
                        ManageKind::Change => {
                            p.change_confirm(&intent.token, &intent.proposal_token, &intent.key)
                                .await
                        }
                        ManageKind::Cancel => {
                            p.cancel_confirm(&intent.token, &intent.proposal_token, &intent.key)
                                .await
                        }
                    };
                    let receipt = match called {
                        Ok(receipt) => receipt,
                        Err(error) => return Some(Err(error)),
                    };
                    if receipt.id != intent.booking_id
                        || receipt.number != intent.booking_number
                        || receipt.state.is_empty()
                    {
                        return Some(Err(invalid(
                            "The booking confirmation is incomplete. Recover the original action.",
                        )));
                    }
                    let mut stored = intent.clone();
                    stored.receipt = Some(receipt.clone());
                    confirm_pending.set(Some(stored));
                    receipt
                }
            };
            match p.manage(&intent.token).await {
                Ok(booking)
                    if booking.id == intent.booking_id
                        && booking.number == intent.booking_number =>
                {
                    if confirm_pending
                        .read()
                        .as_ref()
                        .is_some_and(|pending| pending.key == intent.key)
                    {
                        confirm_pending.set(None);
                        confirm_edit.set(None);
                        confirm_selected.set(Vec::new());
                        confirm_quote_intent.set(None);
                    }
                    let mut refresh = confirm_manage;
                    refresh.restart();
                    Some(Ok(ManageOutcome {
                        receipt,
                        booking,
                        refund: intent.refund,
                    }))
                }
                _ => Some(Err(invalid(
                    "Your confirmation was received, but booking history could not refresh. Recover to refresh it; the confirmation will not be submitted again.",
                ))),
            }
        }
    });
    let mut manage_doc_intent = use_signal(|| None::<(String, String)>);
    let doc_port = port.clone();
    let manage_doc_res = use_resource(move || {
        let p = doc_port.clone();
        async move {
            match manage_doc_intent.read().clone() {
                Some((token, id)) => Some(p.document(&token, &id).await),
                None => None,
            }
        }
    });
    let mut recover_number = use_signal(String::new);
    let mut recover_email = use_signal(String::new);
    let mut recover_intent = use_signal(|| None::<RecoverIntent>);
    let recover_port = port.clone();
    let recover_res = use_resource(move || {
        let p = recover_port.clone();
        async move {
            match recover_intent.read().clone() {
                Some(intent) => Some(p.recover(&intent.number, &intent.email).await),
                None => None,
            }
        }
    });
    let catalog_got = catalog_res.read();
    let catalog_state: Option<Result<Vec<Hotel>, CustomerError>> = (*catalog_got).clone();
    let search_got = search_res.read();
    let search_state: Option<Option<Result<Vec<OfferGroup>, CustomerError>>> =
        (*search_got).clone();
    let quote_got = quote_res.read();
    let quote_state: Option<Option<Result<Quoted, CustomerError>>> = (*quote_got).clone();
    let reserve_got = reserve_res.read();
    let reserve_state: Option<Option<Result<Receipt, CustomerError>>> = (*reserve_got).clone();
    let manage_got = manage_res.read();
    let manage_state: Option<Option<Result<ManagedBooking, CustomerError>>> = (*manage_got).clone();
    let recover_got = recover_res.read();
    let recover_state: Option<Option<Result<(), CustomerError>>> = (*recover_got).clone();
    let catalog_hotels: Vec<Hotel> = match &catalog_state {
        Some(Ok(hotels)) => hotels.clone(),
        _ => Vec::new(),
    };
    let fixed_hotel: Option<Hotel> = property_id.as_ref().and_then(|want| {
        catalog_hotels
            .iter()
            .find(|hotel| hotel.id == *want)
            .cloned()
    });
    let groups: Vec<OfferGroup> = match &search_state {
        Some(Some(Ok(groups))) => groups.clone(),
        _ => Vec::new(),
    };
    let quoted: Option<Quoted> = match &quote_state {
        Some(Some(Ok(quoted))) => Some(quoted.clone()),
        _ => None,
    };
    let receipt: Option<Receipt> = match &reserve_state {
        Some(Some(Ok(receipt))) => Some(receipt.clone()),
        _ => None,
    };
    let pending = reserve_pending.read().clone();
    let current_step = *step.read();
    let retry_catalog = Callback::new(move |_: ()| {
        let mut r = catalog_res;
        r.restart();
    });
    let property_for_search = property_id.clone();
    let on_search = Callback::new(move |_: ()| {
        if reserve_pending.read().is_some() {
            local_error.set(Some(
                "Recover the original reservation before searching again.".to_owned(),
            ));
            return;
        }
        let child_ages = match parse_child_ages(&children.read()) {
            Ok(ages) => ages,
            Err(error) => {
                local_error.set(Some(booking_error_line(&error)));
                return;
            }
        };
        let adults_value: i64 = match adults.read().trim().parse() {
            Ok(value) => value,
            Err(_) => {
                local_error.set(Some("Adults per room must be a whole number.".to_owned()));
                return;
            }
        };
        let quantity_value: i64 = match quantity.read().trim().parse() {
            Ok(value) => value,
            Err(_) => {
                local_error.set(Some(
                    "Rooms per selection must be a whole number.".to_owned(),
                ));
                return;
            }
        };
        let search = SearchInput {
            arrival: arrival.read().clone(),
            departure: departure.read().clone(),
            adults: adults_value,
            child_ages,
            quantity: quantity_value,
        };
        if let Err(error) = validate_search(&search) {
            local_error.set(Some(booking_error_line(&error)));
            return;
        }
        let filter = property_for_search.clone().or_else(|| {
            let picked = selected_hotel.read().clone();
            (!picked.is_empty()).then_some(picked)
        });
        local_error.set(None);
        rooms.set(Vec::new());
        quote_intent.set(None);
        agreed.set(false);
        step.set(0);
        search_intent.set(Some(SearchIntent {
            search,
            property_id: filter,
        }));
        let mut r = search_res;
        r.restart();
        let mut q = quote_res;
        q.restart();
    });
    let groups_for_add = groups.clone();
    let on_add_room = Callback::new(move |key: String| {
        if reserve_pending.read().is_some() {
            local_error.set(Some(
                "Recover the original reservation before changing rooms.".to_owned(),
            ));
            return;
        }
        let Some((hotel_id, rate_id)) = key.split_once('\u{1}') else {
            return;
        };
        let found = groups_for_add
            .iter()
            .find(|group| group.hotel.id == hotel_id)
            .and_then(|group| {
                group
                    .offers
                    .iter()
                    .flat_map(|offer| offer.lines.iter())
                    .find(|line| line.rate_id == rate_id)
                    .map(|line| (group.hotel.id.clone(), line.clone()))
            });
        let Some((hotel_id, line)) = found else {
            local_error.set(Some(
                "That room is no longer available. Search again.".to_owned(),
            ));
            return;
        };
        let picked = selected_hotel.read().clone();
        if !rooms.read().is_empty() && !picked.is_empty() && picked != hotel_id {
            local_error.set(Some(
                "A reservation belongs to one hotel. Remove selected rooms to switch hotels."
                    .to_owned(),
            ));
            return;
        }
        if rooms.read().len() >= 10 {
            local_error.set(Some(
                "A reservation can include at most 10 room selections. Remove a room to add another."
                    .to_owned(),
            ));
            return;
        }
        local_error.set(None);
        selected_hotel.set(hotel_id);
        let mut next = rooms.read().clone();
        next.push(RoomSelection {
            type_id: line.type_id,
            rate_id: line.rate_id,
            arrival: line.arrival,
            departure: line.departure,
            adults: line.adults,
            child_ages: line.child_ages,
            quantity: line.quantity,
        });
        rooms.set(next);
    });
    let property_for_remove = property_id.clone();
    let on_remove_room = Callback::new(move |index: usize| {
        if reserve_pending.read().is_some() {
            return;
        }
        let mut next = rooms.read().clone();
        if index < next.len() {
            next.remove(index);
        }
        if next.is_empty() {
            let keep = property_for_remove.clone().unwrap_or_default();
            selected_hotel.set(keep);
        }
        rooms.set(next);
    });
    let on_review = Callback::new(move |_: ()| {
        if reserve_pending.read().is_some() {
            local_error.set(Some(
                "Recover the original reservation before requesting a fresh quote.".to_owned(),
            ));
            return;
        }
        let guest = GuestInput {
            name: guest_name.read().clone(),
            email: guest_email.read().clone(),
            phone: guest_phone.read().clone(),
        };
        if let Err(error) = validate_guest(&guest) {
            local_error.set(Some(booking_error_line(&error)));
            return;
        }
        if rooms.read().is_empty() || selected_hotel.read().is_empty() {
            local_error.set(Some(
                "Choose your rooms before reviewing the price.".to_owned(),
            ));
            return;
        }
        local_error.set(None);
        quote_intent.set(Some(QuoteIntent {
            property_id: selected_hotel.read().clone(),
            rooms: rooms.read().clone(),
        }));
        step.set(2);
        let mut r = quote_res;
        r.restart();
    });
    let quoted_for_reserve = quoted.clone();
    let on_reserve = Callback::new(move |_: ()| {
        if !*agreed.read() {
            local_error.set(Some(
                "Review the dates, full price and cancellation terms first.".to_owned(),
            ));
            return;
        }
        let Some(quoted_now) = quoted_for_reserve.clone() else {
            local_error.set(Some("Review the original price first.".to_owned()));
            return;
        };
        let guest = GuestInput {
            name: guest_name.read().clone(),
            email: guest_email.read().clone(),
            phone: guest_phone.read().clone(),
        };
        let guest = match validate_guest(&guest) {
            Ok(guest) => guest,
            Err(error) => {
                local_error.set(Some(booking_error_line(&error)));
                return;
            }
        };
        let want = ReserveIntent {
            property_id: selected_hotel.read().clone(),
            quote_token: quoted_now.token.clone(),
            guest,
            notes: notes.read().trim().to_owned(),
            key: String::new(),
        };
        let intent = match reserve_pending.read().clone() {
            Some(existing) => {
                if existing.property_id != want.property_id
                    || existing.quote_token != want.quote_token
                    || existing.guest != want.guest
                    || existing.notes != want.notes
                {
                    local_error.set(Some(
                        "Recover the original reservation first. Your newer details are retained."
                            .to_owned(),
                    ));
                    return;
                }
                existing
            }
            None => match mint_reservation_key() {
                Some(key) => ReserveIntent { key, ..want },
                None => {
                    local_error.set(Some(
                        "Secure request key is unavailable. Reload the page, then try again."
                            .to_owned(),
                    ));
                    return;
                }
            },
        };
        local_error.set(None);
        reserve_pending.set(Some(intent.clone()));
        reserve_intent.set(Some(intent));
        let mut r = reserve_res;
        r.restart();
    });
    let on_recover_reserve = Callback::new(move |_: ()| {
        let Some(intent) = reserve_pending.read().clone() else {
            return;
        };
        local_error.set(None);
        reserve_intent.set(Some(intent));
        let mut r = reserve_res;
        r.restart();
    });
    let on_discard_pending = Callback::new(move |_: ()| {
        reserve_pending.set(None);
        reserve_intent.set(None);
        let mut r = reserve_res;
        r.restart();
    });
    let property_for_new = property_id.clone();
    let on_new_booking = Callback::new(move |_: ()| {
        reserve_pending.set(None);
        reserve_intent.set(None);
        rooms.set(Vec::new());
        quote_intent.set(None);
        agreed.set(false);
        step.set(0);
        search_intent.set(None);
        if property_for_new.is_none() {
            selected_hotel.set(String::new());
        }
        let mut a = reserve_res;
        a.restart();
        let mut b = quote_res;
        b.restart();
        let mut c = search_res;
        c.restart();
    });
    let on_manage = Callback::new(move |_: ()| {
        let token = manage_token.read().trim().to_owned();
        if token.is_empty() {
            local_error.set(Some("Enter the private booking link token.".to_owned()));
            return;
        }
        local_error.set(None);
        manage_selected.set(Vec::new());
        manage_edit.set(None);
        manage_quote_intent.set(None);
        manage_confirm_intent.set(None);
        manage_doc_intent.set(None);
        manage_intent.set(Some(token));
        let mut r = manage_res;
        r.restart();
        let mut q = manage_quote_res;
        q.restart();
        let mut c = manage_confirm_res;
        c.restart();
        let mut d = manage_doc_res;
        d.restart();
    });
    let on_toggle_room = Callback::new(move |stay_id: String| {
        let mut selected = manage_selected.read().clone();
        match selected.iter().position(|seen| seen == &stay_id) {
            Some(pos) => {
                selected.remove(pos);
            }
            None => selected.push(stay_id),
        }
        manage_selected.set(selected);
    });
    let on_open_manage = Callback::new(move |kind: ManageKind| {
        if manage_pending.read().is_some() {
            local_error.set(Some(
                "Recover the original booking action before starting another change."
                    .to_owned(),
            ));
            return;
        }
        let confirm_state = (*manage_confirm_res.read()).clone();
        let manage_state_now = (*manage_res.read()).clone();
        let Some(booking) = current_booking(&confirm_state, &manage_state_now) else {
            local_error.set(Some("Load the booking before changing rooms.".to_owned()));
            return;
        };
        let selected = manage_selected.read().clone();
        let drafts: Vec<ChangeItemDraft> = booking
            .rooms
            .iter()
            .filter(|room| selected.contains(&room.id) && room.state == "reserved")
            .map(|room| ChangeItemDraft {
                stay_id: room.id.clone(),
                type_id: room.type_id.clone(),
                rate_id: room.rate_id.clone(),
                arrival: room.arrival.clone(),
                departure: room.departure.clone(),
                adults: room.adults,
                child_ages: room.child_ages.clone(),
            })
            .collect();
        if drafts.is_empty() {
            local_error.set(Some("Choose at least one reserved room.".to_owned()));
            return;
        }
        local_error.set(None);
        manage_quote_intent.set(None);
        manage_edit.set(Some(ManageEdit { kind, drafts }));
        let mut q = manage_quote_res;
        q.restart();
    });
    let on_draft_arrival = Callback::new(move |(stay_id, value): (String, String)| {
        let current = manage_edit.read().clone();
        if let Some(mut edit) = current {
            for draft in edit.drafts.iter_mut() {
                if draft.stay_id == stay_id {
                    draft.arrival = value.clone();
                }
            }
            manage_edit.set(Some(edit));
        }
    });
    let on_draft_departure = Callback::new(move |(stay_id, value): (String, String)| {
        let current = manage_edit.read().clone();
        if let Some(mut edit) = current {
            for draft in edit.drafts.iter_mut() {
                if draft.stay_id == stay_id {
                    draft.departure = value.clone();
                }
            }
            manage_edit.set(Some(edit));
        }
    });
    let on_draft_rate = Callback::new(move |(stay_id, rate_id): (String, String)| {
        let confirm_state = (*manage_confirm_res.read()).clone();
        let manage_state_now = (*manage_res.read()).clone();
        let Some(booking) = current_booking(&confirm_state, &manage_state_now) else {
            return;
        };
        let Some(rate) = booking.editable_rates.iter().find(|rate| rate.id == rate_id) else {
            return;
        };
        let current = manage_edit.read().clone();
        if let Some(mut edit) = current {
            for draft in edit.drafts.iter_mut() {
                if draft.stay_id == stay_id {
                    draft.rate_id = rate.id.clone();
                    draft.type_id = rate.type_id.clone();
                }
            }
            manage_edit.set(Some(edit));
        }
    });
    let on_review_manage_quote = Callback::new(move |_: ()| {
        let Some(edit) = manage_edit.read().clone() else {
            return;
        };
        let token = manage_token.read().trim().to_owned();
        if token.is_empty() {
            local_error.set(Some("Enter the private booking link token.".to_owned()));
            return;
        }
        if manage_pending.read().is_some() {
            local_error.set(Some(
                "Recover the original booking action before reviewing different changes."
                    .to_owned(),
            ));
            return;
        }
        let confirm_state = (*manage_confirm_res.read()).clone();
        let manage_state_now = (*manage_res.read()).clone();
        let Some(booking) = current_booking(&confirm_state, &manage_state_now) else {
            local_error.set(Some("Load the booking before changing rooms.".to_owned()));
            return;
        };
        if edit.kind == ManageKind::Change {
            for draft in &edit.drafts {
                let Some(room) = booking.rooms.iter().find(|room| room.id == draft.stay_id)
                else {
                    local_error.set(Some("Select the current booking rooms again.".to_owned()));
                    return;
                };
                if let Some(message) = change_draft_error(&booking, room, draft) {
                    local_error.set(Some(message));
                    return;
                }
            }
        }
        local_error.set(None);
        manage_quote_intent.set(Some(ManageQuoteIntent {
            kind: edit.kind,
            token,
            drafts: edit.drafts.clone(),
        }));
        let mut q = manage_quote_res;
        q.restart();
    });
    let on_back_manage_quote = Callback::new(move |_: ()| {
        manage_quote_intent.set(None);
        let mut q = manage_quote_res;
        q.restart();
    });
    let on_close_manage_edit = Callback::new(move |_: ()| {
        manage_edit.set(None);
        manage_quote_intent.set(None);
        let mut q = manage_quote_res;
        q.restart();
    });
    let on_confirm_manage = Callback::new(move |_: ()| {
        let Some(edit) = manage_edit.read().clone() else {
            return;
        };
        let quote_state_now = (*manage_quote_res.read()).clone();
        let Some(Some(Ok(quote))) = quote_state_now else {
            local_error.set(Some("Review the price and terms before confirming.".to_owned()));
            return;
        };
        let confirm_state = (*manage_confirm_res.read()).clone();
        let manage_state_now = (*manage_res.read()).clone();
        let Some(booking) = current_booking(&confirm_state, &manage_state_now) else {
            local_error.set(Some("Load the booking before confirming.".to_owned()));
            return;
        };
        let token = manage_token.read().trim().to_owned();
        let want = ManagePending {
            kind: edit.kind,
            proposal_token: quote.token.clone(),
            key: String::new(),
            refund: quote.refund,
            booking_id: booking.id.clone(),
            booking_number: booking.number.clone(),
            token: token.clone(),
            receipt: None,
        };
        let intent = match manage_pending.read().clone() {
            Some(existing) => {
                if existing.kind != want.kind
                    || existing.proposal_token != want.proposal_token
                    || existing.booking_id != want.booking_id
                    || existing.booking_number != want.booking_number
                    || existing.token != want.token
                {
                    local_error.set(Some(
                        "Recover the original booking action before reviewing different changes."
                            .to_owned(),
                    ));
                    return;
                }
                existing
            }
            None => match mint_reservation_key() {
                Some(key) => ManagePending {
                    key,
                    ..want
                },
                None => {
                    local_error.set(Some(
                        "Secure request key is unavailable. Reload the page, then try again."
                            .to_owned(),
                    ));
                    return;
                }
            },
        };
        local_error.set(None);
        manage_pending.set(Some(intent.clone()));
        manage_confirm_intent.set(Some(intent));
        let mut c = manage_confirm_res;
        c.restart();
    });
    let on_recover_manage = Callback::new(move |_: ()| {
        let Some(intent) = manage_pending.read().clone() else {
            return;
        };
        let token = manage_token.read().trim().to_owned();
        let confirm_state = (*manage_confirm_res.read()).clone();
        let manage_state_now = (*manage_res.read()).clone();
        let booking = current_booking(&confirm_state, &manage_state_now);
        let matches = token == intent.token
            && booking.as_ref().is_some_and(|loaded| {
                loaded.id == intent.booking_id && loaded.number == intent.booking_number
            });
        if !matches {
            local_error.set(Some(
                "Booking context changed. Return to the original booking before recovering this action."
                    .to_owned(),
            ));
            return;
        }
        local_error.set(None);
        manage_confirm_intent.set(Some(intent));
        let mut c = manage_confirm_res;
        c.restart();
    });
    let on_discard_manage_confirm = Callback::new(move |_: ()| {
        manage_pending.set(None);
        manage_confirm_intent.set(None);
        let mut c = manage_confirm_res;
        c.restart();
    });
    let on_refresh_manage = Callback::new(move |_: ()| {
        let mut r = manage_res;
        r.restart();
    });
    let on_load_manage_document = Callback::new(move |id: String| {
        let token = manage_token.read().trim().to_owned();
        if token.is_empty() {
            local_error.set(Some("Enter the private booking link token.".to_owned()));
            return;
        }
        local_error.set(None);
        manage_doc_intent.set(Some((token, id)));
        let mut d = manage_doc_res;
        d.restart();
    });
    let on_recover_access = Callback::new(move |_: ()| {
        if recover_number.read().trim().is_empty() {
            local_error.set(Some("Enter the confirmation number.".to_owned()));
            return;
        }
        if recover_email.read().trim().is_empty() {
            local_error.set(Some("Enter the booking email address.".to_owned()));
            return;
        }
        local_error.set(None);
        recover_intent.set(Some(RecoverIntent {
            number: recover_number.read().trim().to_owned(),
            email: recover_email.read().trim().to_owned(),
        }));
        let mut r = recover_res;
        r.restart();
    });
    let on_use_token = Callback::new(move |token: String| {
        manage_token.set(token);
        manage_intent.set(None);
    });
    let error_text = local_error.read().clone();
    let reserve_error: Option<CustomerError> = match &reserve_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let manage_quote_got = manage_quote_res.read();
    let manage_quote_state: Option<Option<Result<ChangeQuote, CustomerError>>> =
        (*manage_quote_got).clone();
    let manage_confirm_got = manage_confirm_res.read();
    let manage_confirm_state: Option<Option<Result<ManageOutcome, CustomerError>>> =
        (*manage_confirm_got).clone();
    let manage_doc_got = manage_doc_res.read();
    let manage_doc_state: Option<Option<Result<GuestDocument, CustomerError>>> =
        (*manage_doc_got).clone();
    let change_outcome: Option<ManageOutcome> = match &manage_confirm_state {
        Some(Some(Ok(outcome))) => Some(outcome.clone()),
        _ => None,
    };
    let managed: Option<ManagedBooking> = match &change_outcome {
        Some(outcome) => Some(outcome.booking.clone()),
        None => match &manage_state {
            Some(Some(Ok(booking))) => Some(booking.clone()),
            _ => None,
        },
    };
    let manage_error: Option<CustomerError> = match &manage_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let search_error: Option<CustomerError> = match &search_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let quote_error: Option<CustomerError> = match &quote_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let recover_done = matches!(&recover_state, Some(Some(Ok(()))));
    let recover_error: Option<CustomerError> = match &recover_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let search_waiting = search_intent.read().is_some() && search_state.is_none();
    let quote_waiting = quote_intent.read().is_some() && quote_state.is_none();
    let reserve_waiting = reserve_intent.read().is_some() && reserve_state.is_none();
    let selected_now = selected_hotel.read().clone();
    let arrival_now = arrival.read().clone();
    let departure_now = departure.read().clone();
    let adults_now = adults.read().clone();
    let children_now = children.read().clone();
    let quantity_now = quantity.read().clone();
    let name_now = guest_name.read().clone();
    let email_now = guest_email.read().clone();
    let phone_now = guest_phone.read().clone();
    let notes_now = notes.read().clone();
    let agreed_now = *agreed.read();
    let token_now = manage_token.read().clone();
    let number_now = recover_number.read().clone();
    let recover_email_now = recover_email.read().clone();
    let rooms_now = rooms.read().clone();
    let catalog_missing =
        property_id.is_some() && matches!(&catalog_state, Some(Ok(_))) && fixed_hotel.is_none();
    let catalog_error: Option<CustomerError> = match &catalog_state {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let catalog_empty = matches!(&catalog_state, Some(Ok(hotels)) if hotels.is_empty());
    let catalog_loading = catalog_state.is_none();
    let manage_waiting = manage_intent.read().is_some() && manage_state.is_none();
    let recover_waiting = recover_intent.read().is_some() && recover_state.is_none();
    let manage_selected_now = manage_selected.read().clone();
    let manage_edit_now = manage_edit.read().clone();
    let manage_pending_now = manage_pending.read().clone();
    let manage_quote_now: Option<ChangeQuote> = match &manage_quote_state {
        Some(Some(Ok(quote))) => Some(quote.clone()),
        _ => None,
    };
    let manage_quote_error: Option<CustomerError> = match &manage_quote_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let manage_confirm_error: Option<CustomerError> = match &manage_confirm_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let manage_doc_now: Option<GuestDocument> = match &manage_doc_state {
        Some(Some(Ok(document))) => Some(document.clone()),
        _ => None,
    };
    let manage_doc_error: Option<CustomerError> = match &manage_doc_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let manage_quote_waiting =
        manage_quote_intent.read().is_some() && manage_quote_state.is_none();
    let manage_confirm_waiting =
        manage_confirm_intent.read().is_some() && manage_confirm_state.is_none();
    let manage_doc_waiting =
        manage_doc_intent.read().is_some() && manage_doc_state.is_none();
    let manage_continuation: Option<String> = match (&change_outcome, &managed) {
        (Some(outcome), Some(booking)) => checkout_continuation(&outcome.receipt, booking),
        _ => None,
    };
    let manage_notice: Option<String> = change_outcome.as_ref().map(|outcome| {
        if manage_continuation.is_some() {
            "Complete the additional payment to apply your change. Your original booking remains confirmed."
                .to_owned()
        } else if outcome.refund > 0 {
            "Your booking has been updated. The refund request is awaiting independent approval."
                .to_owned()
        } else {
            "Your booking has been updated.".to_owned()
        }
    });
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            div { class: "cus-head",
                p { class: "cus-eyebrow", "Customer · {holding_slug}" }
                h1 { class: "cus-title", "Book a stay" }
            }
            if let Some(text) = &error_text {
                p { class: "cus-error", role: "alert", "{text}" }
            }
            if catalog_loading {
                p { class: "cus-muted", "Loading hotels…" }
            }
            if let Some(error) = &catalog_error {
                div { class: "cus-load-error", role: "alert",
                    p { class: "cus-error", "{booking_error_line(error)}" }
                    button {
                        class: "cus-btn cus-btn-ghost",
                        onclick: move |_| retry_catalog.call(()),
                        "Try again"
                    }
                }
            }
            if catalog_empty {
                div { class: "cus-empty",
                    p { class: "cus-empty-title", "Online reservations are not open yet" }
                    p { class: "cus-muted", "Our hotels will appear here when they are ready to accept direct bookings." }
                }
            }
            if catalog_missing {
                p { class: "cus-error", role: "alert", "That hotel was not found." }
            }
            if let Some(hotel) = &fixed_hotel {
                section { class: "cus-card", aria_label: "Hotel",
                    h2 { class: "cus-h2", "{hotel.name}" }
                    p { class: "cus-muted", "{hotel.description}" }
                    p { class: "cus-muted", "{hotel.address}" }
                    p { class: "cus-muted", "Check-in {hotel.check_in} · Check-out {hotel.check_out} · {hotel.timezone}" }
                    p { class: "cus-muted", "{hotel.contact_email} · {hotel.contact_phone}" }
                }
            }
            if let Some(receipt) = &receipt {
                section { class: "cus-card", aria_label: "Reservation confirmation",
                    h2 { class: "cus-h2", "{receipt_title(&receipt.state)} · {receipt.number}" }
                    p { "{receipt.hotel_name} · {receipt.guest_name} · {money_text(&receipt.currency, receipt.total)}" }
                    p { class: "cus-muted", "{receipt_note(receipt)}" }
                    if receipt.state == "payment_pending" {
                        if let Some(url) = &receipt.checkout_url {
                            if checkout_url_ok(url) {
                                a { class: "cus-btn", href: "{url}", "Continue to secure payment" }
                            }
                        }
                    }
                    if let Some(refund) = &receipt.refund_state {
                        p { class: "cus-muted", "Refund: {refund}" }
                    }
                    button {
                        class: "cus-btn cus-btn-ghost",
                        onclick: {
                            let token = receipt.management_token.clone();
                            move |_| on_use_token.call(token.clone())
                        },
                        "Use my booking token below"
                    }
                    button {
                        class: "cus-btn cus-btn-ghost",
                        onclick: move |_| on_new_booking.call(()),
                        "Book another stay"
                    }
                }
            } else {
                ol { class: "cus-chips", aria_label: "Booking steps",
                    li { class: "cus-chip", "1 · Find rooms" }
                    li { class: "cus-chip", "2 · Guest details" }
                    li { class: "cus-chip", "3 · Review and confirm" }
                }
                if pending.is_some() {
                    div { class: "cus-empty", role: "alert",
                        p { class: "cus-muted", "The result of your original reservation is uncertain. Recover it before starting another request. Your newer details are retained." }
                        button {
                            class: "cus-btn cus-btn-ghost",
                            disabled: reserve_waiting,
                            onclick: move |_| on_recover_reserve.call(()),
                            "Recover original reservation"
                        }
                    }
                }
                if let Some(error) = &reserve_error {
                    div { class: "cus-load-error", role: "alert",
                        p { class: "cus-error", "{booking_error_line(error)}" }
                        if matches!(error, CustomerError::Conflict(_) | CustomerError::Invalid(_)) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                onclick: move |_| on_discard_pending.call(()),
                                "Discard and start over"
                            }
                        }
                    }
                }
                section { class: "cus-card", aria_label: "Find rooms",
                    h2 { class: "cus-h2", "Find rooms" }
                    if property_id.is_none() {
                        label { class: "cus-support-label", "Hotel"
                            select {
                                class: "cus-input",
                                onchange: move |event| selected_hotel.set(event.value()),
                                option { value: "", selected: selected_now.is_empty(), "All hotels" }
                                for hotel in catalog_hotels.iter() {
                                    option {
                                        key: "{hotel.id}",
                                        value: "{hotel.id}",
                                        selected: hotel.id == selected_now,
                                        "{hotel.name}"
                                    }
                                }
                            }
                        }
                    }
                    label { class: "cus-support-label", "Check-in"
                        input {
                            class: "cus-input",
                            r#type: "date",
                            required: true,
                            value: "{arrival_now}",
                            oninput: move |event| arrival.set(event.value()),
                        }
                    }
                    label { class: "cus-support-label", "Check-out"
                        input {
                            class: "cus-input",
                            r#type: "date",
                            required: true,
                            value: "{departure_now}",
                            oninput: move |event| departure.set(event.value()),
                        }
                    }
                    label { class: "cus-support-label", "Adults per room"
                        input {
                            class: "cus-input",
                            r#type: "number",
                            min: "1",
                            max: "50",
                            required: true,
                            value: "{adults_now}",
                            oninput: move |event| adults.set(event.value()),
                        }
                    }
                    label { class: "cus-support-label", "Child ages per room"
                        input {
                            class: "cus-input",
                            value: "{children_now}",
                            placeholder: "Leave blank for adults only, for example 4, 9",
                            oninput: move |event| children.set(event.value()),
                        }
                    }
                    label { class: "cus-support-label", "Rooms per selection"
                        input {
                            class: "cus-input",
                            r#type: "number",
                            min: "1",
                            max: "20",
                            required: true,
                            value: "{quantity_now}",
                            oninput: move |event| quantity.set(event.value()),
                        }
                    }
                    p { class: "cus-note", "Every guest counts toward room capacity." }
                    button {
                        class: "cus-btn",
                        disabled: search_waiting || pending.is_some() || catalog_missing,
                        onclick: move |_| on_search.call(()),
                        "Search availability"
                    }
                    if search_waiting {
                        p { class: "cus-muted", "Loading…" }
                    }
                    if let Some(error) = &search_error {
                        p { class: "cus-error", role: "alert", "{booking_error_line(error)}" }
                    }
                }
                if !groups.is_empty() {
                    section { class: "cus-card", aria_label: "Choose your rooms",
                        h2 { class: "cus-h2", "Choose your rooms" }
                        if groups.iter().all(|group| group.offers.is_empty()) {
                            p { class: "cus-muted", "No rooms match these dates and guests. Try different dates or contact the hotel." }
                        }
                        for group in groups.iter() {
                            div { key: "hotel-{group.hotel.id}",
                                h3 { "{group.hotel.name}" }
                                p { class: "cus-muted", "{group.hotel.address}" }
                                for offer in group.offers.iter() {
                                    for line in offer.lines.iter() {
                                        article { key: "{group.hotel.id}-{line.rate_id}",
                                            h4 { "{line.room_name}" }
                                            p { class: "cus-muted", "{line.rate_name} · {line.quantity} room(s) · {line.arrival} to {line.departure}" }
                                            if !line.inclusions.is_empty() {
                                                p { class: "cus-muted", "{line.inclusions}" }
                                            }
                                            if let Some(policy) = &offer.policy_text {
                                                p { class: "cus-note", "{policy}" }
                                            }
                                            p { strong { "{money_text(&offer.currency, offer.total)}" } " entire stay" }
                                            p { class: "cus-muted", "Pay now {money_text(&offer.currency, offer.due_now)} · Pay at hotel {money_text(&offer.currency, offer.due_at_hotel)}" }
                                            button {
                                                class: "cus-btn cus-btn-ghost",
                                                disabled: pending.is_some(),
                                                onclick: {
                                                    let hotel_id = group.hotel.id.clone();
                                                    let rate_id = line.rate_id.clone();
                                                    move |_| on_add_room.call(format!("{hotel_id}\u{1}{rate_id}"))
                                                },
                                                "Add rooms"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if !rooms_now.is_empty() {
                    section { class: "cus-card", aria_label: "Your selection",
                        h3 { class: "cus-h2", "Your selection" }
                        div { class: "cus-rows",
                            for (index, room) in rooms_now.iter().enumerate() {
                                div { key: "room-{index}", class: "cus-row cus-row-static",
                                    span { class: "cus-row-title", "{room.arrival} to {room.departure} · {room.quantity} room(s)" }
                                    button {
                                        class: "cus-btn cus-btn-ghost",
                                        disabled: pending.is_some(),
                                        onclick: move |_| on_remove_room.call(index),
                                        "Remove"
                                    }
                                }
                            }
                        }
                        if current_step == 0 {
                            button {
                                class: "cus-btn",
                                onclick: move |_| step.set(1),
                                "Continue to guest details"
                            }
                        }
                    }
                }
                if current_step >= 1 && !rooms_now.is_empty() {
                    section { class: "cus-card", aria_label: "Guest details",
                        h2 { class: "cus-h2", "Guest details" }
                        label { class: "cus-support-label", "Full name"
                            input {
                                class: "cus-input",
                                r#type: "text",
                                required: true,
                                maxlength: "200",
                                autocomplete: "name",
                                value: "{name_now}",
                                oninput: move |event| guest_name.set(event.value()),
                            }
                        }
                        label { class: "cus-support-label", "Email"
                            input {
                                class: "cus-input",
                                r#type: "email",
                                required: true,
                                maxlength: "254",
                                autocomplete: "email",
                                value: "{email_now}",
                                oninput: move |event| guest_email.set(event.value()),
                            }
                        }
                        label { class: "cus-support-label", "Phone"
                            input {
                                class: "cus-input",
                                r#type: "tel",
                                required: true,
                                maxlength: "80",
                                autocomplete: "tel",
                                value: "{phone_now}",
                                oninput: move |event| guest_phone.set(event.value()),
                            }
                        }
                        label { class: "cus-support-label", "Special requests"
                            textarea {
                                class: "cus-input",
                                rows: "3",
                                maxlength: "2000",
                                value: "{notes_now}",
                                oninput: move |event| notes.set(event.value()),
                            }
                        }
                        if current_step == 1 {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                onclick: move |_| step.set(0),
                                "Back to rooms"
                            }
                            button {
                                class: "cus-btn",
                                disabled: pending.is_some(),
                                onclick: move |_| on_review.call(()),
                                "Review price and policy"
                            }
                        }
                    }
                }
                if current_step >= 2 && !rooms_now.is_empty() {
                    section { class: "cus-card", aria_label: "Review your stay",
                        h2 { class: "cus-h2", "Review your stay" }
                        if quote_waiting {
                            p { class: "cus-muted", "Loading…" }
                        }
                        if let Some(error) = &quote_error {
                            p { class: "cus-error", role: "alert", "{booking_error_line(error)}" }
                        }
                        if let Some(quoted_now) = &quoted {
                            for line in quoted_now.quote.lines.iter() {
                                p { "{line.room_name} · {line.rate_name} · {line.arrival} to {line.departure} · {money_text(&quoted_now.quote.currency, line.total)}" }
                            }
                            p { strong { "{money_text(&quoted_now.quote.currency, quoted_now.quote.total)}" } }
                            p { class: "cus-muted", "Pay now {money_text(&quoted_now.quote.currency, quoted_now.quote.due_now)} · Pay at hotel {money_text(&quoted_now.quote.currency, quoted_now.quote.due_at_hotel)}" }
                            if let Some(policy) = &quoted_now.quote.policy_text {
                                p { class: "cus-note", "{policy}" }
                            }
                            label { class: "cus-evidence",
                                input {
                                    r#type: "checkbox",
                                    checked: agreed_now,
                                    onchange: move |_| {
                                        let current = *agreed.read();
                                        agreed.set(!current);
                                    },
                                }
                                "I have reviewed the dates, full price and cancellation terms."
                            }
                            button {
                                class: "cus-btn cus-btn-ghost",
                                disabled: reserve_waiting,
                                onclick: move |_| step.set(1),
                                "Back / refresh quote"
                            }
                            button {
                                class: "cus-btn",
                                disabled: reserve_waiting || pending.is_some(),
                                onclick: move |_| on_reserve.call(()),
                                if reserve_waiting {
                                    "Preparing booking…"
                                } else if quoted_now.quote.due_now > 0 {
                                    "Continue to secure payment"
                                } else {
                                    "Confirm reservation"
                                }
                            }
                        } else if quote_error.is_none() && !quote_waiting {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                onclick: move |_| on_review.call(()),
                                "Review price and policy"
                            }
                        }
                    }
                }
            }
            section { class: "cus-card", aria_label: "Manage your booking",
                h2 { class: "cus-h2", "Manage your booking" }
                label { class: "cus-support-label", "Private booking link token"
                    input {
                        class: "cus-input",
                        r#type: "password",
                        autocomplete: "off",
                        value: "{token_now}",
                        oninput: move |event| manage_token.set(event.value()),
                    }
                }
                button {
                    class: "cus-btn",
                    disabled: manage_waiting,
                    onclick: move |_| on_manage.call(()),
                    "Load booking"
                }
                if let Some(error) = &manage_error {
                    p { class: "cus-error", role: "alert", "{booking_error_line(error)}" }
                }
                if let Some(notice) = &manage_notice {
                    p { class: "cus-note", role: "status", "{notice}" }
                }
                if let Some(url) = &manage_continuation {
                    a { class: "cus-btn", href: "{url}", "Continue to secure payment" }
                }
                if let Some(pending) = &manage_pending_now {
                    div { class: "cus-empty", role: "alert",
                        if pending.receipt.is_some() {
                            p { class: "cus-muted", "Your confirmation was received. Refresh booking history to finish." }
                        } else {
                            p { class: "cus-muted", "The result of your original confirmation is uncertain. Recover it before making other changes." }
                        }
                        button {
                            class: "cus-btn cus-btn-ghost",
                            disabled: manage_confirm_waiting,
                            onclick: move |_| on_recover_manage.call(()),
                            if pending.receipt.is_some() {
                                "Refresh confirmed booking"
                            } else {
                                "Recover original confirmation"
                            }
                        }
                    }
                }
                if let Some(error) = &manage_confirm_error {
                    p { class: "cus-error", role: "alert", "{booking_error_line(error)}" }
                    if matches!(error, CustomerError::Conflict(_) | CustomerError::Invalid(_)) {
                        button {
                            class: "cus-btn cus-btn-ghost",
                            onclick: move |_| on_discard_manage_confirm.call(()),
                            "Discard and review again"
                        }
                    }
                }
                if let Some(booking) = &managed {
                    dl { class: "cus-fields",
                        div { class: "cus-field", dt { "Booking" } dd { "{booking.number}" } }
                        div { class: "cus-field", dt { "State" } dd { "{booking.state}" } }
                        div { class: "cus-field", dt { "Hotel" } dd { "{booking.hotel_name}" } }
                        div { class: "cus-field", dt { "Guest" } dd { "{booking.guest_name}" } }
                        div { class: "cus-field", dt { "Payment" } dd { "{booking.payment_state}" } }
                        div { class: "cus-field", dt { "Total" } dd { "{money_text(&booking.currency, booking.total)}" } }
                        if let Some(due) = booking.due_at_hotel {
                            div { class: "cus-field", dt { "Pay at hotel" } dd { "{money_text(&booking.currency, due)}" } }
                        }
                    }
                    if !booking.purchases_new_work {
                        if booking.purchases_settle_existing {
                            p { class: "cus-note", "Existing bookings remain available. You can shorten or cancel eligible stays; contact the hotel for other changes." }
                        } else {
                            p { class: "cus-note", "Your booking history and documents are available. Contact the hotel for further changes." }
                        }
                    }
                    div { class: "cus-rows",
                        for room in booking.rooms.iter() {
                            div { key: "manage-{room.id}", class: "cus-row cus-row-static",
                                label { class: "cus-support-label",
                                    input {
                                        r#type: "checkbox",
                                        checked: manage_selected_now.contains(&room.id),
                                        disabled: room.state != "reserved" || booking.pending_change.is_some() || manage_pending_now.is_some() || manage_edit_now.is_some(),
                                        aria_label: "Select {room.room_name} {room.arrival}",
                                        onchange: {
                                            let stay_id = room.id.clone();
                                            move |_| on_toggle_room.call(stay_id.clone())
                                        },
                                    }
                                    span { class: "cus-row-title", "{room.room_name} · {room.arrival} to {room.departure} · {room.state}" }
                                }
                                span { class: "cus-row-sub", "{room.adults} adult(s) · {room.child_ages.len()} child(ren)" }
                                if let Some(policy) = &room.policy_text {
                                    span { class: "cus-row-sub", "{policy}" }
                                }
                                span { class: "cus-row-amount", "{money_text(&booking.currency, room.nights_total)}" }
                            }
                        }
                    }
                    if booking.pending_change.is_some() {
                        div { class: "cus-empty",
                            p { class: "cus-muted", "Your original booking remains confirmed while the change awaits payment." }
                            button {
                                class: "cus-btn cus-btn-ghost",
                                disabled: manage_waiting,
                                onclick: move |_| on_refresh_manage.call(()),
                                "Refresh payment status"
                            }
                        }
                    }
                    div { class: "cus-actions",
                        button {
                            class: "cus-btn",
                            disabled: manage_selected_now.is_empty() || manage_quote_waiting || manage_confirm_waiting || manage_pending_now.is_some() || booking.editable_rates.is_empty() || (!booking.purchases_settle_existing && !booking.purchases_new_work),
                            onclick: move |_| on_open_manage.call(ManageKind::Change),
                            "Change selected rooms"
                        }
                        button {
                            class: "cus-btn cus-btn-ghost",
                            disabled: manage_selected_now.is_empty() || manage_quote_waiting || manage_confirm_waiting || manage_pending_now.is_some() || !booking.purchases_settle_existing,
                            onclick: move |_| on_open_manage.call(ManageKind::Cancel),
                            "Cancel selected rooms"
                        }
                        button {
                            class: "cus-btn cus-btn-ghost",
                            disabled: manage_waiting || manage_confirm_waiting,
                            onclick: move |_| on_refresh_manage.call(()),
                            "Refresh booking"
                        }
                    }
                    if !booking.refunds.is_empty() {
                        h3 { class: "cus-h2", "Refunds" }
                        div { class: "cus-rows",
                            for refund in booking.refunds.iter() {
                                div { key: "refund-{refund.id}", class: "cus-row cus-row-static",
                                    span { class: "cus-row-title", "{money_text(&booking.currency, refund.amount_minor)} · {refund_label(&refund.state)}" }
                                    span { class: "cus-row-sub", "{refund.reason}" }
                                }
                            }
                        }
                    }
                    if !booking.documents.is_empty() {
                        h3 { class: "cus-h2", "Documents" }
                        div { class: "cus-rows",
                            for document in booking.documents.iter() {
                                div { key: "doc-{document.id}", class: "cus-row cus-row-static",
                                    span { class: "cus-row-title", "{document.kind} · {crate::tickets::format_day(document.created_at)}" }
                                    button {
                                        class: "cus-btn cus-btn-ghost",
                                        disabled: manage_doc_waiting,
                                        onclick: {
                                            let id = document.id.clone();
                                            move |_| on_load_manage_document.call(id.clone())
                                        },
                                        "View document"
                                    }
                                }
                            }
                        }
                        if let Some(error) = &manage_doc_error {
                            p { class: "cus-error", role: "alert", "{booking_error_line(error)}" }
                        }
                        if let Some(document) = &manage_doc_now {
                            dl { class: "cus-fields",
                                div { class: "cus-field", dt { "Document" } dd { "{document.kind} · {document.number}" } }
                                div { class: "cus-field", dt { "Hotel" } dd { "{document.hotel}" } }
                                div { class: "cus-field", dt { "Date" } dd { "{document.date}" } }
                                div { class: "cus-field", dt { "Guest" } dd { "{document.guest} · {document.guest_account}" } }
                                div { class: "cus-field", dt { "Total" } dd { "{money_text(&document.currency, document.amount)}" } }
                                div { class: "cus-field", dt { "Balance due at issue" } dd { "{money_text(&document.currency, document.due_at_issue)}" } }
                            }
                            div { class: "cus-rows",
                                for entry in document.entries.iter() {
                                    div { class: "cus-row cus-row-static",
                                        span { class: "cus-row-title", "{entry.date} · {entry.description}" }
                                        span { class: "cus-row-sub", "Net {money_text(&document.currency, entry.net)} · Service {money_text(&document.currency, entry.service)} · Tax {money_text(&document.currency, entry.tax)}" }
                                        span { class: "cus-row-amount", "{money_text(&document.currency, entry.total)}" }
                                    }
                                }
                            }
                        }
                    }
                    if !booking.history.is_empty() {
                        h3 { class: "cus-h2", "Booking history" }
                        div { class: "cus-rows",
                            for item in booking.history.iter() {
                                div { class: "cus-row cus-row-static",
                                    span { class: "cus-row-title", "{crate::tickets::format_day(item.at)} · {item.action}" }
                                }
                            }
                        }
                    }
                    if !booking.hotel_address.is_empty() || !booking.hotel_contact_phone.is_empty() || !booking.hotel_contact_email.is_empty() {
                        p { class: "cus-muted", "{booking.hotel_address} · {booking.hotel_contact_phone} · {booking.hotel_contact_email}" }
                    }
                }
                if let (Some(booking), Some(edit)) = (&managed, &manage_edit_now) {
                    section { class: "cus-card", aria_label: "Booking change",
                        h2 { class: "cus-h2",
                            if edit.kind == ManageKind::Change {
                                "Change your stay"
                            } else {
                                "Review cancellation"
                            }
                        }
                        if let Some(quote) = &manage_quote_now {
                            p { class: "cus-muted", "Review the changes before confirming. Your original booking remains confirmed until any additional payment succeeds." }
                            div { class: "cus-rows",
                                for item in quote.items.iter() {
                                    div { key: "quote-{item.stay_id}", class: "cus-row cus-row-static",
                                        span { class: "cus-row-title",
                                            "{quote_item_label(edit.kind, item, booking)}"
                                        }
                                    }
                                }
                            }
                            dl { class: "cus-fields",
                                div { class: "cus-field", dt { "Cancellation fee" } dd { "{money_text(&booking.currency, quote.fee)}" } }
                                div { class: "cus-field", dt { "Selected rooms: pay at hotel after this change" } dd { "{money_text(&booking.currency, quote.items.iter().map(|item| item.due_at_hotel).sum::<i64>())}" } }
                                div { class: "cus-field", dt { "Additional payment" } dd { "{money_text(&booking.currency, quote.due_now)}" } }
                                div { class: "cus-field", dt { "Refund to request" } dd { "{money_text(&booking.currency, quote.refund)}" } }
                            }
                            p { class: "cus-note", "Refunds need independent approval. Cancelled rooms are released immediately." }
                            if let Some(error) = &manage_confirm_error {
                                p { class: "cus-error", role: "alert", "{booking_error_line(error)}" }
                            }
                            div { class: "cus-actions",
                                button {
                                    class: "cus-btn cus-btn-ghost",
                                    disabled: manage_pending_now.is_some() || manage_confirm_waiting,
                                    onclick: move |_| on_back_manage_quote.call(()),
                                    "Back"
                                }
                                button {
                                    class: "cus-btn",
                                    disabled: manage_pending_now.is_some() || manage_confirm_waiting,
                                    onclick: move |_| on_confirm_manage.call(()),
                                    "Confirm changes"
                                }
                                if manage_pending_now.is_some() {
                                    button {
                                        class: "cus-btn cus-btn-ghost",
                                        onclick: move |_| on_close_manage_edit.call(()),
                                        "Close and keep confirmation"
                                    }
                                }
                            }
                        } else {
                            for draft in edit.drafts.iter() {
                                div { key: "draft-{draft.stay_id}", class: "cus-field-block",
                                    h3 { class: "cus-h2",
                                        "{room_name_of(booking, &draft.stay_id)}"
                                    }
                                    if edit.kind == ManageKind::Change {
                                        label { class: "cus-support-label", "Check-in"
                                            input {
                                                class: "cus-input",
                                                r#type: "date",
                                                required: true,
                                                value: "{draft.arrival}",
                                                min: if booking.purchases_new_work { String::new() } else { booking.rooms.iter().find(|room| room.id == draft.stay_id).map(|room| room.arrival.clone()).unwrap_or_default() },
                                                max: if booking.purchases_new_work { String::new() } else { date_days(&draft.departure).map(|days| days_text(days - 1)).unwrap_or_default() },
                                                onchange: {
                                                    let stay_id = draft.stay_id.clone();
                                                    move |event| on_draft_arrival.call((stay_id.clone(), event.value()))
                                                },
                                            }
                                        }
                                        label { class: "cus-support-label", "Check-out"
                                            input {
                                                class: "cus-input",
                                                r#type: "date",
                                                required: true,
                                                value: "{draft.departure}",
                                                min: date_days(&draft.arrival).map(|days| days_text(days + 1)).unwrap_or_default(),
                                                max: if booking.purchases_new_work { String::new() } else { booking.rooms.iter().find(|room| room.id == draft.stay_id).map(|room| room.departure.clone()).unwrap_or_default() },
                                                onchange: {
                                                    let stay_id = draft.stay_id.clone();
                                                    move |event| on_draft_departure.call((stay_id.clone(), event.value()))
                                                },
                                            }
                                        }
                                        label { class: "cus-support-label", "Room and rate"
                                            select {
                                                class: "cus-input",
                                                required: true,
                                                disabled: !booking.purchases_new_work,
                                                onchange: {
                                                    let stay_id = draft.stay_id.clone();
                                                    move |event| on_draft_rate.call((stay_id.clone(), event.value()))
                                                },
                                                for rate in booking.editable_rates.iter() {
                                                    option {
                                                        key: "rate-{rate.id}",
                                                        value: "{rate.id}",
                                                        selected: rate.id == draft.rate_id,
                                                        "{rate.room_name} · {rate.name}"
                                                    }
                                                }
                                            }
                                        }
                                    } else {
                                        p { class: "cus-muted", "This room will be cancelled according to its accepted cancellation terms." }
                                    }
                                }
                            }
                            if let Some(error) = &manage_quote_error {
                                p { class: "cus-error", role: "alert", "{booking_error_line(error)}" }
                            }
                            div { class: "cus-actions",
                                button {
                                    class: "cus-btn",
                                    disabled: manage_quote_waiting || manage_pending_now.is_some(),
                                    onclick: move |_| on_review_manage_quote.call(()),
                                    "Review price and terms"
                                }
                                button {
                                    class: "cus-btn cus-btn-ghost",
                                    onclick: move |_| on_close_manage_edit.call(()),
                                    if manage_pending_now.is_some() {
                                        "Close and keep confirmation"
                                    } else {
                                        "Close"
                                    }
                                }
                            }
                        }
                    }
                }
                h3 { class: "cus-h2", "Find your booking" }
                label { class: "cus-support-label", "Confirmation number"
                    input {
                        class: "cus-input",
                        value: "{number_now}",
                        oninput: move |event| recover_number.set(event.value()),
                    }
                }
                label { class: "cus-support-label", "Booking email"
                    input {
                        class: "cus-input",
                        r#type: "email",
                        value: "{recover_email_now}",
                        oninput: move |event| recover_email.set(event.value()),
                    }
                }
                button {
                    class: "cus-btn cus-btn-ghost",
                    disabled: recover_waiting,
                    onclick: move |_| on_recover_access.call(()),
                    "Email a private link"
                }
                if recover_done {
                    p { class: "cus-note", "If these details match a booking, an access link will be emailed to you." }
                }
                if let Some(error) = &recover_error {
                    p { class: "cus-error", role: "alert", "{booking_error_line(error)}" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<(String, Vec<(String, String)>, String)>>,
        reply: Mutex<Option<(u16, String)>>,
    }

    impl Fake {
        fn respond(&self, status: u16, body: &str) {
            *self.reply.lock().unwrap() = Some((status, body.to_owned()));
        }
        fn calls(&self) -> Vec<(String, Vec<(String, String)>, String)> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Transport for Fake {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_owned(), headers.to_vec(), String::new()));
            let (status, body) = self.reply.lock().unwrap().clone().unwrap();
            Ok(TransportResponse { status, body })
        }
        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            let (status, body) = self.reply.lock().unwrap().clone().unwrap();
            Ok(TransportResponse { status, body })
        }
        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            let (status, body) = self.reply.lock().unwrap().clone().unwrap();
            Ok(TransportResponse { status, body })
        }
    }

    fn port(fake: Fake) -> HttpBookingPort<Fake> {
        HttpBookingPort::new(
            "https://api.example.test",
            "acme",
            "https://acme.example.test",
            vec![
                (
                    "authorization".to_owned(),
                    "Bearer caller-secret".to_owned(),
                ),
                ("x-erpx-context-company".to_owned(), "co-spoof".to_owned()),
            ],
            fake,
        )
        .unwrap()
    }

    fn hotel_json() -> serde_json::Value {
        serde_json::json!({
            "id": "hotel-1",
            "name": "Hotel One",
            "description": "Desc",
            "address": "1 Road",
            "contactEmail": "stay@example.test",
            "contactPhone": "021234567",
            "currency": "THB",
            "checkIn": "14:00",
            "checkOut": "12:00",
            "timezone": "Asia/Bangkok",
            "images": [],
            "roomContent": [{"typeId": "type-1", "description": "Sea view"}]
        })
    }

    fn quote_json() -> serde_json::Value {
        serde_json::json!({
            "propertyId": "hotel-1",
            "currency": "THB",
            "total": 321000,
            "dueNow": 0,
            "dueAtHotel": 321000,
            "lines": [{
                "typeId": "type-1",
                "rateId": "rate-1",
                "arrival": "2026-11-01",
                "departure": "2026-11-03",
                "adults": 2,
                "childAges": [],
                "quantity": 1,
                "roomName": "Deluxe",
                "rateName": "Base",
                "inclusions": "",
                "nights": [
                    {"date": "2026-11-01", "net": 100000, "service": 0, "tax": 7000, "total": 107000},
                    {"date": "2026-11-02", "net": 200000, "service": 0, "tax": 14000, "total": 214000}
                ],
                "total": 321000,
                "dueNow": 0,
                "dueAtHotel": 321000
            }]
        })
    }

    #[test]
    fn catalog_strips_caller_credentials_and_parses_hotels() {
        let fake = Fake::default();
        fake.respond(
            200,
            &serde_json::json!({"data": [hotel_json()]}).to_string(),
        );
        let port = port(fake);
        let hotels = futures_block(port.catalog());
        assert_eq!(hotels.unwrap()[0].id, "hotel-1");
        let calls = port.transport.calls();
        assert_eq!(
            calls[0].0,
            "https://api.example.test/api/public/booking/acme/catalog"
        );
        assert!(
            !calls[0]
                .1
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        );
        assert!(
            !calls[0]
                .1
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
        );
    }

    #[test]
    fn stale_mixed_case_duplicates_strip_but_explicit_identity_survives() {
        let mut stale: Vec<(String, String)> = vec![
            ("Authorization".into(), "Bearer stale-1".into()),
            ("AUTHORIZATION".into(), "Bearer stale-2".into()),
            ("Cookie".into(), "session=stale".into()),
            ("COOKIE".into(), "other=stale".into()),
            ("Origin".into(), "https://evil.example.test".into()),
            ("ORIGIN".into(), "https://evil2.example.test".into()),
            ("Content-Type".into(), "text/plain".into()),
            ("CONTENT-TYPE".into(), "text/html".into()),
            ("Idempotency-Key".into(), "stale-key-1".into()),
            ("IDEMPOTENCY-KEY".into(), "stale-key-2".into()),
            ("X-Erpx-Context-Company".into(), "co-stale".into()),
            ("x-request-id".into(), "req-1".into()),
        ];
        for name in CTX_HEADERS {
            stale.push((name.to_ascii_uppercase(), "tenant-stale".into()));
        }
        let vals = |headers: &[(String, String)], name: &str| -> Vec<String> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        let fake = Fake::default();
        fake.respond(
            200,
            &serde_json::json!({"data": [hotel_json()]}).to_string(),
        );
        let booked = HttpBookingPort::new(
            "https://api.example.test",
            "acme",
            "https://acme.example.test",
            stale,
            fake,
        )
        .unwrap();
        futures_block(booked.catalog()).unwrap();
        let calls = booked.transport.calls();
        for name in [
            "authorization",
            "cookie",
            "origin",
            "content-type",
            "idempotency-key",
        ] {
            assert!(
                vals(&calls[0].1, name).is_empty(),
                "{name}: {:?}",
                calls[0].1
            );
        }
        for name in CTX_HEADERS {
            assert!(
                vals(&calls[0].1, name).is_empty(),
                "{name}: {:?}",
                calls[0].1
            );
        }
        assert_eq!(vals(&calls[0].1, "x-request-id"), vec!["req-1".to_owned()]);
        assert_eq!(
            vals(&calls[0].1, "accept"),
            vec!["application/json".to_owned()]
        );
        booked.transport.respond(
            200,
            &serde_json::json!({"data": manage_json()}).to_string(),
        );
        futures_block(booked.manage("manage-tok")).unwrap();
        let calls = booked.transport.calls();
        assert_eq!(
            vals(&calls[1].1, "authorization"),
            vec!["Bearer manage-tok".to_owned()]
        );
        assert!(vals(&calls[1].1, "idempotency-key").is_empty());
        assert_eq!(
            vals(&calls[1].1, "origin"),
            vec!["https://acme.example.test".to_owned()]
        );
        assert_eq!(
            vals(&calls[1].1, "content-type"),
            vec!["application/json".to_owned()]
        );
        assert!(vals(&calls[1].1, "cookie").is_empty());
        for name in CTX_HEADERS {
            assert!(
                vals(&calls[1].1, name).is_empty(),
                "{name}: {:?}",
                calls[1].1
            );
        }
        booked.transport.respond(
            200,
            r#"{"data":{"id":"res-1","number":"BK-1","state":"confirmed","checkoutUrl":"https://checkout.stripe.com/pay/cs-1","attemptToken":"attempt-secret"}}"#,
        );
        futures_block(
            booked.change_confirm("manage-tok", "proposal-secret", "change-key-0001"),
        )
        .unwrap();
        let calls = booked.transport.calls();
        assert_eq!(
            vals(&calls[2].1, "authorization"),
            vec!["Bearer manage-tok".to_owned()]
        );
        assert_eq!(
            vals(&calls[2].1, "idempotency-key"),
            vec!["change-key-0001".to_owned()]
        );
        for name in CTX_HEADERS {
            assert!(
                vals(&calls[2].1, name).is_empty(),
                "{name}: {:?}",
                calls[2].1
            );
        }
    }

    fn futures_block<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll};
        let waker = std::task::Waker::noop().clone();
        let mut context = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn availability_rejects_other_hotel_quote() {
        let mut other = quote_json();
        other["propertyId"] = serde_json::json!("hotel-2");
        let data = serde_json::json!([{"hotel": hotel_json(), "offers": [other]}]);
        assert!(offers_of(&data).is_err());
    }

    #[test]
    fn search_validation_bounds_nights_and_dates() {
        let search = SearchInput {
            arrival: "2026-11-01".into(),
            departure: "2026-11-03".into(),
            adults: 2,
            child_ages: vec![4, 9],
            quantity: 1,
        };
        assert!(validate_search(&search).is_ok());
        let reversed = SearchInput {
            departure: "2026-11-01".into(),
            ..search.clone()
        };
        assert!(validate_search(&reversed).is_err());
        let impossible = SearchInput {
            arrival: "2026-02-30".into(),
            ..search
        };
        assert!(validate_search(&impossible).is_err());
    }

    #[test]
    fn checkout_url_requires_exact_stripe_host() {
        assert!(checkout_url_ok("https://checkout.stripe.com/c/pay/cs_1"));
        assert!(!checkout_url_ok("https://checkout.stripe.com.evil.test/x"));
        assert!(!checkout_url_ok("http://checkout.stripe.com/x"));
        assert!(!checkout_url_ok("https://user@checkout.stripe.com/x"));
        assert!(!checkout_url_ok("https://checkout.stripe.com:8443/x"));
        assert!(!checkout_url_ok("https://checkout.stripe.com:443/x"));
        assert!(!checkout_url_ok("https://checkout.stripe.com./x"));
        assert!(!checkout_url_ok(
            "https://checkout.stripe.com\\@evil.test/x"
        ));
        assert!(!checkout_url_ok("https://checkout.stripe.com/c/pay/cs_1 "));
        assert!(!checkout_url_ok("https://user:pass@checkout.stripe.com/x"));
    }

    #[test]
    fn receipt_requires_thb_guest_match_and_management_token() {
        let guest = GuestInput {
            name: "Ada".into(),
            email: "ada@example.test".into(),
            phone: "021".into(),
        };
        let data = serde_json::json!({
            "id": "res-1",
            "number": "BK-1",
            "version": 1,
            "state": "confirmed",
            "hotel": {"id": "hotel-1", "name": "Hotel One", "address": "1 Road", "contactEmail": "a@b.test", "contactPhone": "1"},
            "guest": {"name": "Ada", "email": "ada@example.test"},
            "currency": "THB",
            "total": 321000,
            "paymentState": "pay_at_hotel",
            "managementToken": "tok-1"
        });
        assert!(receipt_of(&data, "hotel-1", &guest).is_ok());
        let mut wrong_guest = data.clone();
        wrong_guest["guest"]["email"] = serde_json::json!("other@example.test");
        assert!(receipt_of(&wrong_guest, "hotel-1", &guest).is_err());
    }

    #[test]
    fn origin_must_be_exact_https_origin() {
        assert!(valid_origin("https://acme.example.test"));
        assert!(!valid_origin("http://acme.example.test"));
        assert!(!valid_origin("https://acme.example.test/path"));
        assert!(!valid_origin("https://user@acme.example.test"));
    }

    #[test]
    fn booking_credentials_stay_out_of_debug() {
        let quoted = Quoted {
            quote: Quote {
                property_id: "hotel-1".into(),
                currency: "THB".into(),
                total: 1,
                due_now: 0,
                due_at_hotel: 1,
                lines: Vec::new(),
                policy_text: None,
            },
            token: "quote-secret".into(),
        };
        assert!(!format!("{quoted:?}").contains("quote-secret"));
        assert_eq!(quoted.token, "quote-secret");
        let receipt = Receipt {
            id: "res-1".into(),
            number: "BK-1".into(),
            version: 1,
            state: "confirmed".into(),
            hotel_id: "hotel-1".into(),
            hotel_name: "Hotel One".into(),
            guest_name: "Ada".into(),
            guest_email: "ada@example.test".into(),
            currency: "THB".into(),
            total: 321000,
            payment_state: "pay_at_hotel".into(),
            management_token: "manage-secret".into(),
            checkout_url: None,
            attempt_token: Some("attempt-secret".into()),
            expires_at: None,
            refund_state: None,
        };
        let rendered = format!("{receipt:?}");
        assert!(!rendered.contains("manage-secret"), "{rendered}");
        assert!(!rendered.contains("attempt-secret"), "{rendered}");
        assert_eq!(receipt.management_token, "manage-secret");
        assert_eq!(receipt.attempt_token.as_deref(), Some("attempt-secret"));
    }

    #[test]
    fn money_text_negative_amounts() {
        assert_eq!(money_text("THB", -321_050), "THB -3210.50");
        assert_eq!(money_text("THB", -100), "THB -1.00");
        assert_eq!(money_text("THB", -1), "THB -0.01");
        assert_eq!(money_text("THB", 150), "THB 1.50");
        assert_eq!(money_text("THB", 0), "THB 0.00");
        assert_eq!(money_text("THB", i64::MIN), "THB -92233720368547758.08");
    }

    #[test]
    fn quote_validates_real_quantity() {
        let room = |quantity| RoomSelection {
            type_id: "type-1".into(),
            rate_id: "rate-1".into(),
            arrival: "2026-11-01".into(),
            departure: "2026-11-03".into(),
            adults: 2,
            child_ages: Vec::new(),
            quantity,
        };
        let reply = serde_json::json!({"data": {"quote": quote_json(), "token": "tok-1"}}).to_string();
        for quantity in [0, 21] {
            let fake = Fake::default();
            fake.respond(200, &reply);
            let port = port(fake);
            let err = futures_block(port.quote("hotel-1", &[room(quantity)])).unwrap_err();
            assert!(
                matches!(err, CustomerError::Invalid(_)),
                "{quantity}: {err:?}"
            );
            assert!(
                port.transport.calls().is_empty(),
                "{quantity} must not reach transport"
            );
        }
        let fake = Fake::default();
        fake.respond(200, &reply);
        let port = port(fake);
        let quoted = futures_block(port.quote("hotel-1", &[room(3)])).unwrap();
        assert_eq!(quoted.token, "tok-1");
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 1);
        let body: serde_json::Value = serde_json::from_str(&calls[0].2).unwrap();
        assert_eq!(body["rooms"][0]["quantity"], serde_json::json!(3));
    }

    fn payment_json() -> serde_json::Value {
        serde_json::json!({
            "number": "BK-1",
            "state": "payment_pending",
            "paymentState": "received",
            "hotel": {"id": "hotel-1", "name": "Hotel One"},
            "checkoutUrl": "https://checkout.stripe.com/c/pay/cs_1",
            "managementToken": "manage-secret",
            "refundState": null,
            "attemptToken": "pay-1.sig",
            "expiresAt": 1799999999000_i64
        })
    }

    #[test]
    fn payment_of_pins_attempt_and_property() {
        let data = payment_json();
        let found = payment_of(&data, "pay-1.sig", Some("hotel-1"))
            .unwrap()
            .unwrap();
        assert_eq!(found.number, "BK-1");
        assert_eq!(found.hotel_id, "hotel-1");
        assert_eq!(found.attempt_token, "pay-1.sig");
        assert_eq!(found.management_token.as_deref(), Some("manage-secret"));
        assert!(polls(&found));
        assert!(pin_ok(&found, &found));
        assert_eq!(
            payment_of(&data, "pay-1.sig", Some("hotel-2")).unwrap(),
            None
        );
        assert!(payment_of(&data, "pay-2.sig", Some("hotel-1")).is_err());
        let mut confirmed = data.clone();
        confirmed["state"] = serde_json::json!("confirmed");
        confirmed["refundState"] = serde_json::json!("succeeded");
        let done = payment_of(&confirmed, "pay-1.sig", None).unwrap().unwrap();
        assert!(!polls(&done));
        assert!(pin_ok(&found, &done));
        let mut other_number = confirmed.clone();
        other_number["number"] = serde_json::json!("BK-2");
        let other = payment_of(&other_number, "pay-1.sig", None)
            .unwrap()
            .unwrap();
        assert!(!pin_ok(&found, &other));
    }

    #[test]
    fn payment_status_gets_attempt_without_credentials() {
        let fake = Fake::default();
        fake.respond(
            200,
            &serde_json::json!({"data": payment_json()}).to_string(),
        );
        let port = port(fake);
        let found = futures_block(port.payment_status("pay-1.sig", Some("hotel-1")))
            .unwrap()
            .unwrap();
        assert_eq!(found.number, "BK-1");
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "https://api.example.test/api/public/booking/acme/reservations?attempt=pay-1.sig"
        );
        assert!(
            !calls[0]
                .1
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        );
        assert!(
            !calls[0]
                .1
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("cookie"))
        );
        assert!(
            !calls[0]
                .1
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
        );
    }

    #[test]
    fn payment_status_validation_makes_no_call() {
        for (attempt, property) in [
            ("", Some("hotel-1")),
            ("pay 1.sig", Some("hotel-1")),
            ("pay\t1", Some("hotel-1")),
            ("pay-1.sig", Some("")),
            ("pay-1.sig", Some("hotel 1")),
        ] {
            let fake = Fake::default();
            fake.respond(
                200,
                &serde_json::json!({"data": payment_json()}).to_string(),
            );
            let port = port(fake);
            let err = futures_block(port.payment_status(attempt, property)).unwrap_err();
            assert!(
                matches!(err, CustomerError::Invalid(_)),
                "{attempt:?} {property:?}: {err:?}"
            );
            assert!(
                port.transport.calls().is_empty(),
                "{attempt:?} must not reach transport"
            );
        }
        let long = "a".repeat(201);
        let fake = Fake::default();
        fake.respond(
            200,
            &serde_json::json!({"data": payment_json()}).to_string(),
        );
        let port = port(fake);
        let err = futures_block(port.payment_status(&long, None)).unwrap_err();
        assert!(matches!(err, CustomerError::Invalid(_)));
        assert!(port.transport.calls().is_empty());
    }

    #[test]
    fn payment_status_not_found_none_and_errors_map() {
        let fake = Fake::default();
        fake.respond(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        );
        let p = port(fake);
        assert_eq!(
            futures_block(p.payment_status("pay-1.sig", Some("hotel-1"))).unwrap(),
            None
        );
        for (status, check) in [
            (401, "unauthorized"),
            (403, "unauthorized"),
            (503, "unavailable"),
            (500, "unavailable"),
        ] {
            let fake = Fake::default();
            fake.respond(status, r#"{"error":{"message":"nope"}}"#);
            let p = port(fake);
            let err = futures_block(p.payment_status("pay-1.sig", None)).unwrap_err();
            let label = match &err {
                CustomerError::Unauthorized => "unauthorized",
                CustomerError::Unavailable(_) => "unavailable",
                other => panic!("{status}: {other:?}"),
            };
            assert_eq!(label, check, "{status}");
        }
        let fake = Fake::default();
        fake.respond(
            200,
            &serde_json::json!({"data": payment_json()}).to_string(),
        );
        let p = port(fake);
        assert_eq!(
            futures_block(p.payment_status("pay-1.sig", Some("hotel-2"))).unwrap(),
            None
        );
        let fake = Fake::default();
        fake.respond(
            200,
            &serde_json::json!({"data": payment_json()}).to_string(),
        );
        let p = port(fake);
        let err = futures_block(p.payment_status("pay-2.sig", None)).unwrap_err();
        assert!(matches!(err, CustomerError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn payment_credentials_stay_out_of_debug() {
        let status = payment_of(&payment_json(), "pay-1.sig", None)
            .unwrap()
            .unwrap();
        let rendered = format!("{status:?}");
        assert!(!rendered.contains("manage-secret"), "{rendered}");
        assert!(!rendered.contains("pay-1.sig"), "{rendered}");
        assert_eq!(
            manage_href("acme", "tok/en"),
            "/book/acme/manage#token=tok%2Fen"
        );
    }

    fn manage_json() -> serde_json::Value {
        serde_json::json!({
            "id": "res-1",
            "number": "BK-1",
            "state": "confirmed",
            "hotel": {
                "id": "hotel-1",
                "name": "Hotel One",
                "address": "1 Road",
                "contactEmail": "stay@example.test",
                "contactPhone": "021234567"
            },
            "guest": {"name": "Ada", "email": "ada@example.test"},
            "paymentState": "pay_at_hotel",
            "currency": "THB",
            "total": 321000,
            "dueAtHotel": 214000,
            "history": [{"at": 1700000000000_i64, "actor": "guest", "action": "created"}],
            "rooms": [{
                "id": "stay-1",
                "typeId": "type-1",
                "rateId": "rate-1",
                "guestAccountId": "guest-1",
                "roomName": "Deluxe",
                "arrival": "2026-11-01",
                "departure": "2026-11-03",
                "adults": 2,
                "childAges": [7],
                "state": "reserved",
                "nights": [
                    {"date": "2026-11-01", "total": 107000},
                    {"date": "2026-11-02", "total": 214000}
                ],
                "policy": {"text": "Free cancellation until 2026-10-25."}
            }],
            "purchases": {"newWork": true, "settleExisting": true, "history": true},
            "editableRates": [
                {"id": "rate-1", "typeId": "type-1", "name": "Base", "roomName": "Deluxe"},
                {"id": "rate-2", "typeId": "type-1", "name": "Flex", "roomName": "Deluxe"}
            ],
            "refunds": [{"id": "refund-1", "amount_minor": 500, "state": "requested", "reason": "cancel"}],
            "documents": [{"id": "doc-1", "kind": "receipt", "created_at": 42}],
            "pendingChange": null
        })
    }

    fn change_draft() -> ChangeItemDraft {
        ChangeItemDraft {
            stay_id: "stay-1".to_owned(),
            type_id: "type-1".to_owned(),
            rate_id: "rate-1".to_owned(),
            arrival: "2026-11-02".to_owned(),
            departure: "2026-11-04".to_owned(),
            adults: 2,
            child_ages: vec![7],
        }
    }

    fn change_quote_json() -> serde_json::Value {
        serde_json::json!({
            "token": "proposal-secret",
            "proposal": {
                "reservationId": "res-1",
                "kind": "change",
                "items": [{
                    "stayId": "stay-1",
                    "quote": {"propertyId": "hotel-1", "total": 428000, "dueNow": 107000, "dueAtHotel": 321000},
                    "oldTotal": 321000,
                    "newTotal": 428000,
                    "fee": 0,
                    "dueAtHotel": 321000,
                    "dueNow": 107000,
                    "refund": 0
                }],
                "dueNow": 107000,
                "refund": 0,
                "fee": 0
            }
        })
    }

    #[test]
    fn managed_of_parses_full_wire_and_minimal_wire() {
        let managed = managed_of(&manage_json()).expect("full manage wire");
        assert_eq!(managed.rooms[0].type_id, "type-1");
        assert_eq!(managed.rooms[0].rate_id, "rate-1");
        assert_eq!(managed.rooms[0].nights_total, 321000);
        assert_eq!(
            managed.rooms[0].policy_text.as_deref(),
            Some("Free cancellation until 2026-10-25.")
        );
        assert!(managed.purchases_new_work && managed.purchases_settle_existing);
        assert_eq!(managed.editable_rates.len(), 2);
        assert_eq!(managed.refunds[0].amount_minor, 500);
        assert_eq!(managed.documents[0].created_at, 42);
        assert_eq!(managed.history[0].action, "created");
        assert_eq!(managed.due_at_hotel, Some(214000));
        assert_eq!(managed.pending_change, None);
        let minimal = managed_of(&serde_json::json!({
            "id": "res-1", "number": "BK-1", "state": "confirmed",
            "hotel": {"name": "Hotel One"}, "guest": {"name": "Ada"},
            "currency": "THB", "total": 100, "paymentState": "pay_at_hotel",
            "rooms": [{"id": "stay-1", "roomName": "Deluxe", "arrival": "2026-11-01", "departure": "2026-11-03", "state": "confirmed"}]
        }))
        .expect("minimal manage wire");
        assert!(!minimal.purchases_new_work && !minimal.purchases_settle_existing);
        assert!(minimal.editable_rates.is_empty() && minimal.refunds.is_empty());
        assert_eq!(minimal.due_at_hotel, None);
    }

    #[test]
    fn managed_of_rejects_malformed_manage_extras() {
        let mut bad = manage_json();
        bad["purchases"]["newWork"] = serde_json::json!("yes");
        assert!(matches!(
            managed_of(&bad),
            Err(CustomerError::Unavailable(_))
        ));
        let mut bad = manage_json();
        bad["pendingChange"] = serde_json::json!({"attemptToken": "", "expiresAt": 9});
        assert!(managed_of(&bad).is_err());
        let mut bad = manage_json();
        bad["rooms"][0]["childAges"] = serde_json::json!([19]);
        assert!(managed_of(&bad).is_err());
        let mut bad = manage_json();
        bad["refunds"][0].as_object_mut().unwrap().remove("amount_minor");
        assert!(managed_of(&bad).is_err());
        let mut bad = manage_json();
        let room0 = bad["rooms"][0].clone();
        bad["rooms"].as_array_mut().unwrap().push(room0);
        assert!(managed_of(&bad).is_err());
    }

    #[test]
    fn http_change_quote_posts_items_and_parses_proposal() {
        let fake = Fake::default();
        fake.respond(
            200,
            &serde_json::json!({"data": change_quote_json()}).to_string(),
        );
        let p = port(fake);
        let quote = futures_block(p.change_quote("manage-tok", &[change_draft()]))
            .expect("change quote");
        assert_eq!(quote.items[0].quote_total, Some(428000));
        assert_eq!(quote.due_now, 107000);
        let calls = p.transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "https://api.example.test/api/public/booking/acme/change-quote"
        );
        assert!(calls[0]
            .1
            .iter()
            .any(|(name, value)| name == "authorization" && value == "Bearer manage-tok"), "{:?}", calls[0].1);
        assert!(!calls[0]
            .1
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("idempotency-key")));
        let body: serde_json::Value = serde_json::from_str(&calls[0].2).unwrap();
        assert_eq!(
            body,
            serde_json::json!({"items": [{
                "stayId": "stay-1",
                "room": {
                    "typeId": "type-1", "rateId": "rate-1",
                    "arrival": "2026-11-02", "departure": "2026-11-04",
                    "adults": 2, "childAges": [7], "quantity": 1
                }
            }]})
        );
    }

    #[test]
    fn http_cancel_quote_posts_stay_ids_only() {
        let fake = Fake::default();
        fake.respond(
            200,
            &serde_json::json!({"data": change_quote_json()}).to_string(),
        );
        let p = port(fake);
        futures_block(p.cancel_quote("manage-tok", &["stay-1".to_owned()]))
            .expect("cancel quote");
        let calls = p.transport.calls();
        assert!(calls[0].0.ends_with("/cancel-quote"));
        let body: serde_json::Value = serde_json::from_str(&calls[0].2).unwrap();
        assert_eq!(body, serde_json::json!({"items": [{"stayId": "stay-1"}]}));
    }

    #[test]
    fn http_change_validation_makes_no_call() {
        let fake = Fake::default();
        let p = port(fake);
        let mut dup = change_draft();
        let err = futures_block(p.change_quote("manage-tok", &[dup.clone(), dup.clone()]))
            .unwrap_err();
        assert!(matches!(err, CustomerError::Invalid(_)));
        dup.adults = 0;
        assert!(futures_block(p.change_quote("manage-tok", &[dup])).is_err());
        assert!(futures_block(p.change_quote("manage-tok", &[])).is_err());
        assert!(futures_block(p.cancel_quote("manage-tok", &[])).is_err());
        assert!(futures_block(p.change_quote("bad token", &[change_draft()])).is_err());
        assert!(p.transport.calls().is_empty());
    }

    #[test]
    fn change_quote_of_rejects_mismatched_totals() {
        let mut bad = change_quote_json();
        bad["proposal"]["dueNow"] = serde_json::json!(1);
        assert!(change_quote_of(&bad).is_err());
        let mut bad = change_quote_json();
        bad["token"] = serde_json::json!("");
        assert!(change_quote_of(&bad).is_err());
        let mut bad = change_quote_json();
        bad["proposal"]["items"][0]["stayId"] = serde_json::json!("");
        assert!(change_quote_of(&bad).is_err());
    }

    #[test]
    fn http_change_confirm_posts_proposal_token_with_key() {
        let fake = Fake::default();
        fake.respond(
            200,
            r#"{"data":{"id":"res-1","number":"BK-1","state":"confirmed","checkoutUrl":"https://checkout.stripe.com/pay/cs-1","attemptToken":"attempt-secret"}}"#,
        );
        let p = port(fake);
        let receipt = futures_block(
            p.change_confirm("manage-tok", "proposal-secret", "change-key-0001"),
        )
        .expect("change receipt");
        assert_eq!(receipt.attempt_token.as_deref(), Some("attempt-secret"));
        let calls = p.transport.calls();
        assert!(calls[0].0.ends_with("/change-confirm"));
        assert!(calls[0]
            .1
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "change-key-0001"));
        assert!(calls[0]
            .1
            .iter()
            .any(|(name, value)| name == "authorization" && value == "Bearer manage-tok"), "{:?}", calls[0].1);
        let body: serde_json::Value = serde_json::from_str(&calls[0].2).unwrap();
        assert_eq!(body, serde_json::json!({"proposalToken": "proposal-secret"}));
        assert!(futures_block(p.cancel_confirm("manage-tok", "", "change-key-0001")).is_err());
        assert!(futures_block(p.change_confirm("manage-tok", "proposal-secret", "x")).is_err());
        assert_eq!(p.transport.calls().len(), 1);
    }

    #[test]
    fn change_receipt_of_rejects_foreign_checkout() {
        let good = serde_json::json!({
            "id": "res-1", "number": "BK-1", "state": "confirmed",
            "checkoutUrl": null, "attemptToken": null
        });
        let receipt = change_receipt_of(&good).expect("null checkout receipt");
        assert_eq!(receipt.checkout_url, None);
        assert_eq!(receipt.attempt_token, None);
        let mut bad = good.clone();
        bad["checkoutUrl"] = serde_json::json!("https://evil.example.test/pay");
        assert!(change_receipt_of(&bad).is_err());
    }

    #[test]
    fn change_draft_error_gates_by_purchase_flags() {
        let mut booking = managed_of(&manage_json()).expect("booking");
        let room = booking.rooms[0].clone();
        let mut draft = change_draft();
        draft.arrival = "2026-11-01".to_owned();
        draft.departure = "2026-11-03".to_owned();
        assert_eq!(change_draft_error(&booking, &room, &draft), None);
        booking.purchases_new_work = false;
        assert_eq!(change_draft_error(&booking, &room, &draft), None);
        let mut extended = draft.clone();
        extended.departure = "2026-11-04".to_owned();
        assert!(change_draft_error(&booking, &room, &extended).is_some());
        let mut rerated = draft.clone();
        rerated.rate_id = "rate-2".to_owned();
        assert!(change_draft_error(&booking, &room, &rerated).is_some());
        booking.purchases_new_work = true;
        assert_eq!(change_draft_error(&booking, &room, &rerated), None);
        let mut bad_rate = draft.clone();
        bad_rate.rate_id = "rate-9".to_owned();
        assert!(change_draft_error(&booking, &room, &bad_rate).is_some());
        let mut reversed = draft.clone();
        reversed.arrival = "2026-11-03".to_owned();
        reversed.departure = "2026-11-03".to_owned();
        assert!(change_draft_error(&booking, &room, &reversed).is_some());
    }

    #[test]
    fn checkout_continuation_requires_exact_pending_attempt() {
        let mut booking = managed_of(&manage_json()).expect("booking");
        let receipt = ChangeReceipt {
            id: "res-1".to_owned(),
            number: "BK-1".to_owned(),
            state: "payment_pending".to_owned(),
            checkout_url: Some("https://checkout.stripe.com/pay/cs-1".to_owned()),
            attempt_token: Some("attempt-1".to_owned()),
        };
        assert!(change_receipt_ok(&booking, &receipt));
        assert_eq!(checkout_continuation(&receipt, &booking), None);
        booking.pending_change = Some(PendingChange {
            attempt_token: "attempt-1".to_owned(),
            expires_at: 9_999,
        });
        assert_eq!(
            checkout_continuation(&receipt, &booking).as_deref(),
            Some("https://checkout.stripe.com/pay/cs-1")
        );
        let mut other = receipt.clone();
        other.attempt_token = Some("attempt-2".to_owned());
        assert_eq!(checkout_continuation(&other, &booking), None);
        let mut foreign = receipt.clone();
        foreign.number = "BK-9".to_owned();
        assert!(!change_receipt_ok(&booking, &foreign));
    }

    #[test]
    fn http_document_posts_id_and_parses_entries() {
        let fake = Fake::default();
        fake.respond(
            200,
            r#"{"data":{"number":"INV-1","kind":"receipt","issuedAt":1700000000000,"date":"2026-11-01","hotel":"Hotel One","currency":"THB","guest":"Ada","guestAccount":"GA-1","amount":107000,"dueAtIssue":0,"entries":[{"date":"2026-11-01","description":"Deluxe night","net":100000,"service":0,"tax":7000,"total":107000}]}}"#,
        );
        let p = port(fake);
        let document = futures_block(p.document("manage-tok", "doc-1")).expect("document");
        assert_eq!(document.entries[0].total, 107000);
        let calls = p.transport.calls();
        assert!(calls[0].0.ends_with("/document"));
        let body: serde_json::Value = serde_json::from_str(&calls[0].2).unwrap();
        assert_eq!(body, serde_json::json!({"id": "doc-1"}));
        assert!(futures_block(p.document("manage-tok", "")).is_err());
        assert_eq!(p.transport.calls().len(), 1);
    }

    #[test]
    fn manage_change_tokens_stay_out_of_debug() {
        let quote = change_quote_of(&change_quote_json()).expect("quote");
        let rendered = format!("{quote:?}");
        assert!(!rendered.contains("proposal-secret"), "{rendered}");
        let pending = PendingChange {
            attempt_token: "attempt-secret".to_owned(),
            expires_at: 1,
        };
        assert!(!format!("{pending:?}").contains("attempt-secret"));
        let receipt = ChangeReceipt {
            id: "res-1".to_owned(),
            number: "BK-1".to_owned(),
            state: "confirmed".to_owned(),
            checkout_url: None,
            attempt_token: Some("attempt-secret".to_owned()),
        };
        assert!(!format!("{receipt:?}").contains("attempt-secret"));
    }
}

use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{escape, valid_command_key};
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedBooking {
    pub id: String,
    pub number: String,
    pub state: String,
    pub hotel_name: String,
    pub guest_name: String,
    pub currency: String,
    pub total: i64,
    pub payment_state: String,
    pub rooms: Vec<ManagedRoom>,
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

fn text_of<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str)
}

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

fn leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = if shifted >= 0 { shifted } else { shifted - 399 } / 400;
    let yoe = shifted - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn date_days(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return None;
    }
    let year: i64 = text[0..4].parse().ok()?;
    let month: i64 = text[5..7].parse().ok()?;
    let day: i64 = text[8..10].parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let month_days = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day < 1 || day > month_days[(month - 1) as usize] {
        return None;
    }
    Some(days_from_civil(year, month, day))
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
        let room = ManagedRoom {
            id: present_text(room, "id", 200).ok_or_else(bad)?,
            room_name: present_text(room, "roomName", 500).ok_or_else(bad)?,
            arrival: present_text(room, "arrival", 32).ok_or_else(bad)?,
            departure: present_text(room, "departure", 32).ok_or_else(bad)?,
            state: present_text(room, "state", 64).ok_or_else(bad)?,
        };
        if rooms.iter().any(|seen: &ManagedRoom| seen.id == room.id) {
            return Err(bad());
        }
        rooms.push(room);
    }
    Ok(ManagedBooking {
        id: present_text(data, "id", 200).ok_or_else(bad)?,
        number: present_text(data, "number", 200).ok_or_else(bad)?,
        state: present_text(data, "state", 64).ok_or_else(bad)?,
        hotel_name: present_text(hotel, "name", 500).ok_or_else(bad)?,
        guest_name: present_text(data.get("guest").ok_or_else(bad)?, "name", 500)
            .ok_or_else(bad)?,
        currency: present_text(data, "currency", 8).ok_or_else(bad)?,
        total: amount_of(data, "total").ok_or_else(bad)?,
        payment_state: present_text(data, "paymentState", 64).ok_or_else(bad)?,
        rooms,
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
}

fn valid_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("https://") else {
        return false;
    };
    if rest.is_empty() || rest.contains(['/', '?', '#', '@']) {
        return false;
    }
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (rest, None),
    };
    !host.is_empty()
        && !host
            .bytes()
            .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
        && !host.chars().any(|ch| ch.is_whitespace() || ch.is_control())
        && port.is_none_or(|port| {
            (1..=5).contains(&port.len())
                && port.bytes().all(|byte| byte.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|value| value > 0)
        })
}

fn valid_token(token: &str) -> bool {
    !token.is_empty()
        && token.encode_utf16().count() <= 200
        && !token
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

fn valid_property_id(property_id: &str) -> bool {
    !property_id.is_empty()
        && property_id.chars().count() <= 128
        && !property_id
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

fn data_of(body: &str) -> Result<Value, CustomerError> {
    let root: Value = serde_json::from_str(body)
        .map_err(|error| CustomerError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| CustomerError::Unavailable("missing data envelope".into()))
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
        format!(
            "{}/api/public/booking/{}/{action}",
            self.base,
            escape(&self.slug)
        )
    }

    fn public_headers(&self) -> Vec<(String, String)> {
        let blocked = [
            "cookie",
            "authorization",
            "origin",
            "content-type",
            "idempotency-key",
        ];
        let mut out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                !blocked.iter().any(|seen| seen.eq_ignore_ascii_case(name))
                    && !CTX_HEADERS
                        .iter()
                        .any(|seen| seen.eq_ignore_ascii_case(name))
            })
            .cloned()
            .collect();
        if !out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        out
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
        manage_intent.set(Some(token));
        let mut r = manage_res;
        r.restart();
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
    let managed: Option<ManagedBooking> = match &manage_state {
        Some(Some(Ok(booking))) => Some(booking.clone()),
        _ => None,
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
                if let Some(booking) = &managed {
                    dl { class: "cus-fields",
                        div { class: "cus-field", dt { "Booking" } dd { "{booking.number}" } }
                        div { class: "cus-field", dt { "State" } dd { "{booking.state}" } }
                        div { class: "cus-field", dt { "Hotel" } dd { "{booking.hotel_name}" } }
                        div { class: "cus-field", dt { "Guest" } dd { "{booking.guest_name}" } }
                        div { class: "cus-field", dt { "Payment" } dd { "{booking.payment_state}" } }
                        div { class: "cus-field", dt { "Total" } dd { "{money_text(&booking.currency, booking.total)}" } }
                    }
                    div { class: "cus-rows",
                        for room in booking.rooms.iter() {
                            div { key: "{room.id}", class: "cus-row cus-row-static",
                                span { class: "cus-row-title", "{room.room_name} · {room.arrival} to {room.departure} · {room.state}" }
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
}

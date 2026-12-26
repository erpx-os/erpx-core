use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use dioxus::prelude::*;

use erpx_client::wire::escape;

use erpx_client::new_intent_nonce;

use crate::port::{
    BookingError, BookingPort, ChangeKind, ChangeQuote, ChangeReceipt, DirectoryEntry,
    DocumentEntry, DocumentRow, EditRoom, Guest, GuestDocument, HistoryRow, Hotel, HotelImage,
    HotelRecord, ManageRate, ManagedBooking, ManagedRoom, Night, PaymentStatus, Purchases, Quote,
    QuoteGrant, QuoteLine, Receipt, ReserveIn, RoomChoice, RoomContent, SearchInput, check_room,
    default_search, plus_days, uuid_key, valid_link, validate_guest, validate_recover,
    validate_search,
};

const CSS: &str = include_str!("booking.css");
const LINK_TEXT: &str = "This link is no longer valid. Request a new booking link, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a BookingError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, BookingError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

static PORT_SCOPES: OnceLock<Mutex<HashMap<usize, (usize, Weak<dyn BookingPort>)>>> =
    OnceLock::new();
static NEXT_PORT_SCOPE: AtomicUsize = AtomicUsize::new(1);

pub fn port_scope(port: &Arc<dyn BookingPort>) -> usize {
    let key = Arc::as_ptr(port).cast::<()>() as usize;
    let mut scopes = PORT_SCOPES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    scopes.retain(|_, (_, weak)| weak.upgrade().is_some());
    if let Some((id, weak)) = scopes.get(&key) {
        if let Some(live) = weak.upgrade() {
            if Arc::ptr_eq(&live, port) {
                return *id;
            }
        }
    }
    let id = NEXT_PORT_SCOPE.fetch_add(1, Ordering::Relaxed);
    scopes.insert(key, (id, Arc::downgrade(port)));
    id
}

pub fn booking_scope(port: &Arc<dyn BookingPort>, first: &str, second: &str) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}",
        port_scope(port),
        first.trim(),
        second.trim()
    )
}

pub fn scoped_view<'a, T>(
    value: Option<&'a (String, Result<T, BookingError>)>,
    scope: &str,
) -> View<'a, T> {
    match value {
        Some((tag, result)) if tag == scope => view(Some(result)),
        _ => View::Wait,
    }
}

pub fn scoped_state<'a, T>(
    value: Option<&'a (String, Option<Result<T, BookingError>>)>,
    scope: &str,
) -> Option<&'a Result<T, BookingError>> {
    match value {
        Some((tag, inner)) if tag == scope => inner.as_ref(),
        _ => None,
    }
}

pub fn money(minor: i64, currency: &str) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let whole = grouped(abs / 100);
    let text = format!("{sign}{whole}.{:02}", abs % 100);
    if currency.trim().is_empty() {
        text
    } else {
        format!("{text} {currency}")
    }
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn error_line(error: &BookingError) -> String {
    match error {
        BookingError::Unauthorized => LINK_TEXT.to_owned(),
        BookingError::NotFound => "That booking record was not found.".to_owned(),
        BookingError::Unavailable(message) => message.clone(),
        BookingError::Invalid(message) => message.clone(),
        BookingError::Conflict(message) => message.clone(),
        BookingError::QuoteRejected(message) => message.clone(),
        BookingError::ProposalStale(message) => message.clone(),
    }
}

pub fn recover_line(error: &BookingError) -> String {
    match error {
        BookingError::Unauthorized => {
            "We could not send the access link. Check the confirmation number and email, then try again."
                .to_owned()
        }
        other => error_line(other),
    }
}

pub fn retryable(error: &BookingError) -> bool {
    matches!(
        error,
        BookingError::Unauthorized | BookingError::Unavailable(_)
    )
}

pub fn catalog_denied(error: &BookingError) -> bool {
    matches!(error, BookingError::NotFound)
}

pub fn show_record(picked: bool, attempt: bool, denied: bool) -> bool {
    picked && !attempt && !denied
}

pub fn show_search(attempt: bool, ready: bool) -> bool {
    !attempt && ready
}

pub fn quote_refresh(error: &BookingError, replayed: bool) -> bool {
    !replayed && matches!(error, BookingError::QuoteRejected(_))
}

pub fn confirm_refresh(error: &BookingError, replayed: bool) -> bool {
    !replayed && matches!(error, BookingError::ProposalStale(_))
}

pub fn definitive(error: &BookingError) -> bool {
    !matches!(error, BookingError::Unavailable(_))
}

pub fn reserve_discard(error: &BookingError, replayed: bool) -> bool {
    definitive(error) && !quote_refresh(error, replayed)
}

pub fn write_revoked(
    quote: &Option<BookingError>,
    confirm: &Option<BookingError>,
    cancel: &Option<BookingError>,
) -> bool {
    matches!(quote.as_ref(), Some(BookingError::Unauthorized))
        || matches!(confirm.as_ref(), Some(BookingError::Unauthorized))
        || matches!(cancel.as_ref(), Some(BookingError::Unauthorized))
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn hotel_row(hotel: &Hotel) -> Row {
    Row {
        id: hotel.id.clone(),
        title: hotel.name.clone(),
        sub: join_bits(&[&hotel.address, &hotel.timezone]),
        amount: String::new(),
    }
}

pub fn offer_row(quote: &Quote) -> Row {
    let first = quote.lines.first();
    Row {
        id: first.map(|line| line.rate_id.clone()).unwrap_or_default(),
        title: first.map(|line| line.room_name.clone()).unwrap_or_default(),
        sub: join_bits(&[
            first
                .map(|line| line.rate_name.as_str())
                .unwrap_or_default(),
            first.map(|line| line.arrival.as_str()).unwrap_or_default(),
            first
                .map(|line| line.departure.as_str())
                .unwrap_or_default(),
        ]),
        amount: money(quote.total, &quote.currency),
    }
}

fn offer_key(quote: &Quote) -> String {
    match quote.lines.first() {
        Some(line) => format!(
            "{}-{}-{}-{}-{}-{}-{}-{}-{}-{}-{}",
            quote.property_id,
            line.type_id,
            line.rate_id,
            line.arrival,
            line.departure,
            line.adults,
            line.quantity,
            line.child_ages
                .iter()
                .map(|age| age.to_string())
                .collect::<Vec<_>>()
                .join("-"),
            quote.total,
            quote.due_now,
            quote.due_at_hotel
        ),
        None => format!(
            "{}--{}-{}-{}",
            quote.property_id, quote.total, quote.due_now, quote.due_at_hotel
        ),
    }
}

pub fn room_row(room: &ManagedRoom) -> Row {
    Row {
        id: room.id.clone(),
        title: room.room_name.clone(),
        sub: join_bits(&[&room.arrival, &room.departure, &room.state]),
        amount: String::new(),
    }
}

pub fn entry_row(entry: &DocumentEntry) -> Row {
    Row {
        id: entry.date.clone(),
        title: entry.description.clone(),
        sub: entry.date.clone(),
        amount: money(entry.total, ""),
    }
}

pub fn hotel_rows(hotels: &[Hotel]) -> Vec<Row> {
    hotels.iter().map(hotel_row).collect()
}

pub fn find_hotel<'a>(hotels: &'a [Hotel], id: &str) -> Option<&'a Hotel> {
    hotels.iter().find(|hotel| hotel.id == id)
}

pub fn record_for<'a>(record: &'a HotelRecord, property_id: &str) -> Option<&'a HotelRecord> {
    (record.hotel.id == property_id).then_some(record)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_hotel(hotels: &[Hotel], id: &str) -> Pick {
    match find_hotel(hotels, id) {
        Some(hotel) => Pick::Show(hotel.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn media_href(slug: &str, publication_id: &str) -> Option<String> {
    let link_ok = |value: &str| {
        !value.is_empty()
            && value.encode_utf16().count() <= 200
            && !value
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
    };
    if !link_ok(slug) || !link_ok(publication_id) {
        return None;
    }
    Some(format!(
        "/api/public/holdings/{}/media-publications/{}/content",
        escape(slug),
        escape(publication_id)
    ))
}

pub fn room_content_of<'a>(hotel: &'a Hotel, type_id: &str) -> Option<&'a RoomContent> {
    hotel.rooms.iter().find(|room| room.type_id == type_id)
}

pub fn content_line(room: &RoomContent) -> String {
    let size = room
        .size_sqm
        .map(|value| format!("{value} m²"))
        .unwrap_or_default();
    join_bits(&[&room.beds, &size, &room.amenities])
}

pub fn nights_total(room: &ManagedRoom) -> i64 {
    room.nights
        .iter()
        .fold(0i64, |sum, night| sum.saturating_add(night.total))
}

pub fn change_due_at_hotel(quoted: &ChangeQuote) -> i64 {
    quoted
        .items
        .iter()
        .fold(0i64, |sum, item| sum.saturating_add(item.due_at_hotel))
}

pub fn night_amounts(quantity: i64, night: &Night) -> (i64, i64, i64, i64) {
    (
        night.net.saturating_mul(quantity),
        night.service.saturating_mul(quantity),
        night.tax.saturating_mul(quantity),
        night.total.saturating_mul(quantity),
    )
}

pub fn policy_line(room: &ManagedRoom) -> &str {
    room.policy_text
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or("Contact the hotel for booking terms")
}

pub fn history_row(row: &HistoryRow) -> Row {
    Row {
        id: row.at.to_string(),
        title: row.action.clone(),
        sub: row.at.to_string(),
        amount: String::new(),
    }
}

pub fn show_history(booking: &ManagedBooking) -> bool {
    booking.purchases.history && !booking.history.is_empty()
}

pub fn can_cancel_all(booking: &ManagedBooking) -> bool {
    booking.purchases.settle_existing
        && booking
            .rooms
            .iter()
            .any(|room| room.state == "reserved")
}

pub fn can_change(booking: &ManagedBooking, selected: &[String]) -> bool {
    if drafts_for(booking, selected, ChangeKind::Change).is_empty() {
        return false;
    }
    if booking.purchases.new_work {
        !booking.editable_rates.is_empty()
    } else {
        booking.purchases.settle_existing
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

pub fn shown_for<'a>(
    status: &'a PaymentStatus,
    attempt: &str,
    hotel_id: Option<&str>,
) -> Option<&'a PaymentStatus> {
    if status.attempt_token != attempt {
        return None;
    }
    match hotel_id {
        Some(hotel) if status.hotel_id != hotel => None,
        _ => Some(status),
    }
}

pub fn auto_poll(error: &BookingError) -> bool {
    *error != BookingError::Unauthorized
}

pub fn pay_title(status: &PaymentStatus) -> &'static str {
    match status.state.as_str() {
        "payment_pending" => "Waiting for payment",
        "expired" => "Payment period expired",
        "refund_review" => "Payment needs review",
        "confirmed" => "Booking confirmed",
        "cancelled" => "Booking cancelled",
        _ => "Checking booking status",
    }
}

pub fn pay_note(status: &PaymentStatus) -> &'static str {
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

pub fn pending_attempt(booking: &ManagedBooking) -> Option<&str> {
    booking
        .pending_change
        .as_ref()
        .map(|pending| pending.attempt_token.as_str())
        .filter(|token| !token.is_empty())
}

pub fn checkout_continuation<'a>(
    receipt: &'a ChangeReceipt,
    booking: &'a ManagedBooking,
) -> Option<&'a str> {
    if receipt.id != booking.id || receipt.number != booking.number {
        return None;
    }
    match (
        receipt
            .attempt_token
            .as_deref()
            .filter(|token| !token.is_empty()),
        pending_attempt(booking),
    ) {
        (Some(attempt), Some(pending)) if attempt == pending => receipt.checkout_url.as_deref(),
        _ => None,
    }
}

pub fn pending_status<'a>(
    booking: &'a ManagedBooking,
    status: &'a PaymentStatus,
) -> Option<&'a PaymentStatus> {
    if status.number != booking.number || status.hotel_id != booking.hotel_id {
        return None;
    }
    (pending_attempt(booking) == Some(status.attempt_token.as_str())).then_some(status)
}

pub fn pending_checkout<'a>(
    status: &'a PaymentStatus,
    booking: &'a ManagedBooking,
) -> Option<&'a str> {
    pending_status(booking, status).and_then(|pinned| pinned.checkout_url.as_deref())
}

pub fn pending_key(booking: &ManagedBooking, status: &PaymentStatus) -> Option<String> {
    pending_status(booking, status)?;
    Some(format!(
        "{}:{}:{}:{}:{}",
        status.attempt_token, status.number, status.hotel_id, status.state, status.payment_state
    ))
}

pub fn proposal_for<'a>(
    quoted: &'a ChangeQuote,
    booking: &ManagedBooking,
) -> Option<&'a ChangeQuote> {
    (quoted.reservation_id == booking.id && quoted.version == booking.version).then_some(quoted)
}

pub fn change_for<'a>(
    receipt: &'a ChangeReceipt,
    booking: &ManagedBooking,
) -> Option<&'a ChangeReceipt> {
    (receipt.id == booking.id && receipt.number == booking.number).then_some(receipt)
}

pub fn receipt_key(receipt: &ChangeReceipt) -> String {
    format!(
        "{}:{}:{}:{}",
        receipt.id,
        receipt.number,
        receipt.attempt_token.as_deref().unwrap_or_default(),
        receipt.state
    )
}

pub fn hotel_line(booking: &ManagedBooking) -> String {
    join_bits(&[&booking.hotel_address, &booking.hotel_phone])
}

pub fn purchase_label(purchases: &Purchases) -> Option<&'static str> {
    if purchases.new_work {
        None
    } else if purchases.settle_existing {
        Some(
            "Existing bookings remain available. You can shorten or cancel eligible stays; contact the hotel for other changes.",
        )
    } else {
        Some(
            "Your booking history and documents are available. Contact the hotel for further changes.",
        )
    }
}

pub fn manage_href(slug: &str, token: &str) -> String {
    format!("/book/{}/manage#token={}", escape(slug), escape(token))
}

pub fn access_key(slug: &str) -> String {
    format!("booking-access:{slug}")
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                out.push((hex(*bytes.get(index + 1)?)? << 4) | hex(*bytes.get(index + 2)?)?);
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn hash_params(hash: &str) -> Vec<(&str, &str)> {
    let body = hash.strip_prefix('#').unwrap_or(hash);
    body.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        })
        .collect()
}

pub fn hash_token(hash: &str) -> Option<String> {
    let mut found = None;
    for (name, value) in hash_params(hash) {
        if percent_decode(name).as_deref() == Some("token") {
            if found.is_some() {
                return None;
            }
            found = percent_decode(value);
        }
    }
    found.filter(|token| valid_link(token))
}

pub fn hash_without_token(hash: &str) -> String {
    let body = hash.strip_prefix('#').unwrap_or(hash);
    body.split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or(pair);
            percent_decode(name).as_deref() != Some("token")
        })
        .collect::<Vec<_>>()
        .join("&")
}

pub fn hash_clears_token(hash: &str) -> bool {
    hash_params(hash)
        .iter()
        .any(|(name, value)| {
            percent_decode(name).as_deref() == Some("token")
                && percent_decode(value).as_deref() == Some("")
        })
}

pub fn manage_token(prop: &str, hash: Option<&str>, stored: Option<&str>) -> Option<String> {
    if valid_link(prop) {
        return Some(prop.to_owned());
    }
    if let Some(hash) = hash {
        if hash_clears_token(hash) {
            return None;
        }
        if let Some(token) = hash_token(hash) {
            return Some(token);
        }
    }
    stored.filter(|token| valid_link(token)).map(str::to_owned)
}

pub fn clear_on_reject(error: &BookingError, token: Option<&str>) -> Option<String> {
    if *error == BookingError::Unauthorized {
        token.map(str::to_owned)
    } else {
        None
    }
}

pub fn manage_effective(prop: &str, current: Option<&str>, switched: bool) -> Option<String> {
    if switched {
        manage_token(prop, None, None)
    } else {
        current.map(str::to_owned)
    }
}

pub fn resolve_live(
    start_scope: &str,
    live_scope: &str,
    start_token: Option<&str>,
    live_token: Option<&str>,
) -> bool {
    start_scope == live_scope && start_token == live_token
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttemptParam {
    Missing,
    Valid(String),
    Invalid,
}

pub fn attempt_param(search: &str) -> AttemptParam {
    let body = search.strip_prefix('?').unwrap_or(search);
    let mut found = None;
    for pair in body.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        };
        if percent_decode(name).as_deref() == Some("attempt") {
            if found.is_some() {
                return AttemptParam::Invalid;
            }
            let Some(decoded) = percent_decode(value) else {
                return AttemptParam::Invalid;
            };
            if !attempt_ok(&decoded) {
                return AttemptParam::Invalid;
            }
            found = Some(decoded);
        }
    }
    match found {
        Some(attempt) => AttemptParam::Valid(attempt),
        None => AttemptParam::Missing,
    }
}

pub fn query_attempt(search: &str) -> Option<String> {
    match attempt_param(search) {
        AttemptParam::Valid(attempt) => Some(attempt),
        _ => None,
    }
}

pub fn search_ready(search: &SearchInput) -> bool {
    validate_search(search).is_ok()
}

pub fn today_text(now: i64) -> String {
    plus_days("1970-01-01", now.div_euclid(86_400_000)).unwrap_or_default()
}

pub fn search_start(search: &SearchInput, now: i64) -> SearchInput {
    if search_ready(search) {
        return search.clone();
    }
    default_search(&today_text(now)).unwrap_or_else(|| search.clone())
}

fn search_defaults_fill(
    search: SearchInput,
    start: SearchInput,
    mut applied: Signal<SearchInput>,
    mut arrival: Signal<String>,
    mut departure: Signal<String>,
    mut adults: Signal<String>,
    mut children: Signal<String>,
    mut quantity: Signal<String>,
) {
    use_future(move || {
        let search = search.clone();
        let start = start.clone();
        async move {
        #[cfg(target_arch = "wasm32")]
        {
            if search_ready(&search) {
                return;
            }
            let today = document::eval("return new Date().toLocaleDateString('en-CA');")
                .join::<String>()
                .await
                .unwrap_or_default();
            let Some(wanted) = default_search(&today) else {
                return;
            };
            if *applied.read() == start {
                applied.set(wanted.clone());
            }
            if *arrival.read() == start.arrival {
                arrival.set(wanted.arrival.clone());
            }
            if *departure.read() == start.departure {
                departure.set(wanted.departure.clone());
            }
            if *adults.read() == start.adults.to_string() {
                adults.set(wanted.adults.to_string());
            }
            let wanted_children = wanted
                .child_ages
                .iter()
                .map(|age| age.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            let start_children = start
                .child_ages
                .iter()
                .map(|age| age.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            if *children.read() == start_children {
                children.set(wanted_children);
            }
            if *quantity.read() == start.quantity.to_string() {
                quantity.set(wanted.quantity.to_string());
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (
                &search,
                &start,
                &mut applied,
                &mut arrival,
                &mut departure,
                &mut adults,
                &mut children,
                &mut quantity,
            );
        }
        }
    });
}

pub fn child_ages_of(text: &str) -> Option<Vec<i64>> {
    text.split(|ch: char| ch.is_whitespace() || ch == ',')
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<i64>().ok())
        .collect()
}

pub fn search_of(
    arrival: &str,
    departure: &str,
    adults: &str,
    children: &str,
    quantity: &str,
) -> Result<SearchInput, BookingError> {
    let whole = |text: &str, message: &str| {
        text.trim()
            .parse::<i64>()
            .map_err(|_| BookingError::Invalid(message.to_owned()))
    };
    let input = SearchInput {
        arrival: arrival.trim().to_owned(),
        departure: departure.trim().to_owned(),
        adults: whole(adults, "Adults per room must be a whole number.")?,
        child_ages: child_ages_of(children).ok_or_else(|| {
            BookingError::Invalid("Child ages must be whole years from 0 to 17.".to_owned())
        })?,
        quantity: whole(quantity, "Rooms per selection must be a whole number.")?,
    };
    validate_search(&input)?;
    Ok(input)
}

pub fn room_of(
    line: &QuoteLine,
    arrival: &str,
    departure: &str,
    adults: &str,
    children: &str,
    quantity: &str,
) -> Result<RoomChoice, BookingError> {
    let whole = |text: &str, message: &str| {
        text.trim()
            .parse::<i64>()
            .map_err(|_| BookingError::Invalid(message.to_owned()))
    };
    let room = RoomChoice {
        type_id: line.type_id.clone(),
        rate_id: line.rate_id.clone(),
        arrival: arrival.trim().to_owned(),
        departure: departure.trim().to_owned(),
        adults: whole(adults, "Adults per room must be a whole number.")?,
        child_ages: child_ages_of(children).ok_or_else(|| {
            BookingError::Invalid("Child ages must be whole years from 0 to 17.".to_owned())
        })?,
        quantity: whole(quantity, "Rooms per selection must be a whole number.")?,
    };
    check_room(&room)?;
    Ok(room)
}

pub fn guest_of(
    name: &str,
    email: &str,
    phone: &str,
    notes: &str,
) -> Result<(Guest, String), BookingError> {
    let guest = validate_guest(&Guest {
        name: name.to_owned(),
        email: email.to_owned(),
        phone: phone.to_owned(),
    })?;
    let notes = notes.trim().to_owned();
    if notes.chars().count() > 2000 {
        return Err(BookingError::Invalid(
            "Special requests must be 2000 characters or less.".to_owned(),
        ));
    }
    Ok((guest, notes))
}

pub fn recover_of(number: &str, email: &str) -> Result<(String, String), BookingError> {
    validate_recover(number, email)
}

pub fn edit_of(
    room: &ManagedRoom,
    rate: &ManageRate,
    arrival: &str,
    departure: &str,
) -> Result<EditRoom, BookingError> {
    let choice = RoomChoice {
        type_id: rate.type_id.clone(),
        rate_id: rate.id.clone(),
        arrival: arrival.trim().to_owned(),
        departure: departure.trim().to_owned(),
        adults: room.adults,
        child_ages: room.child_ages.clone(),
        quantity: 1,
    };
    check_room(&choice)?;
    Ok(EditRoom {
        stay_id: room.id.clone(),
        room: Some(choice),
    })
}

pub fn check_edit_bounds(
    room: &ManagedRoom,
    edit: &EditRoom,
    new_work: bool,
) -> Result<(), BookingError> {
    if new_work {
        return Ok(());
    }
    let Some(choice) = &edit.room else {
        return Ok(());
    };
    if choice.arrival < room.arrival || choice.departure > room.departure {
        return Err(BookingError::Invalid(
            "Existing bookings can only be shortened or cancelled. Contact the hotel for other changes."
                .to_owned(),
        ));
    }
    Ok(())
}

pub fn refund_label(state: &str) -> &'static str {
    match state {
        "requested" => "Awaiting independent approval",
        "approved" => "Refund approved",
        "requires_action" => "Waiting for bank details",
        "processing" => "Refund in progress",
        "succeeded" => "Refund completed",
        "failed" => "Refund failed; hotel review required",
        _ => "Refund status unknown; hotel review required",
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(target_arch = "wasm32")]
fn now_ms() -> i64 {
    0
}

async fn clock_now() -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        match document::eval("Date.now()").join::<f64>().await {
            Ok(millis) if millis > 0.0 => millis as i64,
            _ => now_ms(),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        now_ms()
    }
}

pub fn proposal_expired(expires_at: i64, now: i64) -> bool {
    now > 0 && expires_at <= now
}

pub fn doc_date(created_at: i64) -> String {
    if created_at <= 0 {
        return String::new();
    }
    plus_days("1970-01-01", created_at.div_euclid(86_400_000)).unwrap_or_default()
}

pub fn entry_line(entry: &DocumentEntry, currency: &str) -> String {
    format!(
        "Net {} · Service {} · Tax {}",
        money(entry.net, currency),
        money(entry.service, currency),
        money(entry.tax, currency)
    )
}

fn esc_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn doc_filename(document: &GuestDocument) -> String {
    let stem: String = document
        .number
        .chars()
        .map(|ch| {
            if ch == '/' || ch == '\\' || ch.is_control() {
                '-'
            } else {
                ch
            }
        })
        .collect();
    let stem = stem.trim().trim_matches('.');
    if stem.is_empty() {
        "document.html".to_owned()
    } else {
        format!("{stem}.html")
    }
}

pub fn doc_html(document: &GuestDocument) -> String {
    let mut rows = String::new();
    for entry in &document.entries {
        rows.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc_html(&entry.date),
            esc_html(&entry.description),
            esc_html(&money(entry.net, &document.currency)),
            esc_html(&money(entry.service, &document.currency)),
            esc_html(&money(entry.tax, &document.currency)),
            esc_html(&money(entry.total, &document.currency)),
        ));
    }
    format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{}</title><style>body{{font:16px system-ui;max-width:900px;margin:40px auto;padding:20px;color:#203631}}table{{width:100%;border-collapse:collapse}}th,td{{text-align:left;padding:12px;border-bottom:1px solid #ddd}}td:last-child{{text-align:right}}@media print{{body{{margin:0}}}}</style><h1>{}</h1><h2>{} · {}</h2><p>{} · {} · {}</p><table><thead><tr><th>Date</th><th>Description</th><th>Net</th><th>Service</th><th>Tax</th><th>Total</th></tr></thead><tbody>{}</tbody></table><h2>Total {}</h2><p>Balance due at issue {}</p><p>Use your browser's Print command to print or save as PDF.</p></html>",
        esc_html(&document.number),
        esc_html(&document.hotel),
        esc_html(&document.kind),
        esc_html(&document.number),
        esc_html(&document.date),
        esc_html(&document.guest),
        esc_html(&document.guest_account),
        rows,
        esc_html(&money(document.amount, &document.currency)),
        esc_html(&money(document.due_at_issue, &document.currency)),
    )
}

pub fn doc_href(document: &GuestDocument) -> String {
    format!("data:text/html;charset=utf-8,{}", escape(&doc_html(document)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sel {
    pub room: RoomChoice,
    pub label: String,
}

pub fn sel_label(line: &QuoteLine) -> String {
    join_bits(&[&line.room_name, &line.rate_name])
}

pub fn sel_qty(cart: &[Sel]) -> i64 {
    cart.iter().map(|item| item.room.quantity).sum()
}

pub fn sel_rooms(cart: &[Sel]) -> Vec<RoomChoice> {
    cart.iter().map(|item| item.room.clone()).collect()
}

pub fn quote_fits(intent: &[RoomChoice], cart: &[Sel]) -> bool {
    sel_rooms(cart) == intent
}

pub fn line_pins(line: &QuoteLine, room: &RoomChoice) -> bool {
    line.type_id == room.type_id
        && line.rate_id == room.rate_id
        && line.arrival == room.arrival
        && line.departure == room.departure
        && line.adults == room.adults
        && line.child_ages == room.child_ages
        && line.quantity == room.quantity
}

pub fn grant_pins(grant: &QuoteGrant, rooms: &[RoomChoice]) -> bool {
    grant.quote.lines.len() == rooms.len()
        && grant
            .quote
            .lines
            .iter()
            .zip(rooms)
            .all(|(line, room)| line_pins(line, room))
}

pub fn grant_for<'a>(
    grant: &'a QuoteGrant,
    property_id: &str,
    room: &RoomChoice,
) -> Option<&'a QuoteGrant> {
    (grant.quote.property_id == property_id && grant_pins(grant, std::slice::from_ref(room)))
        .then_some(grant)
}

pub fn booked_for<'a>(receipt: &'a Receipt, property_id: &str) -> Option<&'a Receipt> {
    (receipt.hotel_id == property_id).then_some(receipt)
}

pub fn add_sel(cart: &[Sel], item: Sel) -> Result<Vec<Sel>, BookingError> {
    check_room(&item.room)?;
    if cart.len() >= 10 {
        return Err(BookingError::Invalid(
            "Choose between 1 and 10 room selections.".to_owned(),
        ));
    }
    if sel_qty(cart) + item.room.quantity > 20 {
        return Err(BookingError::Invalid(
            "Book at most 20 rooms online; contact the hotel for groups.".to_owned(),
        ));
    }
    let mut next = cart.to_vec();
    next.push(item);
    Ok(next)
}

pub fn cart_hotel_ok(
    cart: &[Sel],
    cart_hotel: Option<&str>,
    property_id: &str,
) -> Result<(), BookingError> {
    if cart.is_empty() {
        return Ok(());
    }
    match cart_hotel {
        Some(seen) if seen == property_id => Ok(()),
        _ => Err(BookingError::Invalid(
            "A reservation belongs to one hotel. Remove selected rooms to switch hotels."
                .to_owned(),
        )),
    }
}

pub fn search_block(pending: bool) -> Option<&'static str> {
    pending.then_some("Recover the original reservation before searching again.")
}

pub fn pick_ok(pending: bool) -> bool {
    !pending
}

pub fn drop_ok(pending: bool, intent: bool, failed: bool) -> bool {
    !pending && (!intent || failed)
}

pub fn submit_ok(waiting: bool) -> bool {
    !waiting
}

pub fn drop_sel(cart: &[Sel], index: usize) -> Vec<Sel> {
    cart.iter()
        .enumerate()
        .filter(|(seen, _)| *seen != index)
        .map(|(_, item)| item.clone())
        .collect()
}

pub const BOOKING_LANGUAGE_COOKIE: &str = "erpx_booking_language";
pub const BOOKING_APPEARANCE_COOKIE: &str = "erpx_appearance";

pub fn parse_language(value: &str) -> &'static str {
    if value == "th" {
        "th"
    } else {
        "en"
    }
}

pub fn parse_theme(value: &str) -> &'static str {
    match value {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    }
}

pub fn cookie_value(raw: &str, name: &str) -> Option<String> {
    for part in raw.split(';') {
        let part = part.trim();
        if let Some((key, value)) = part.split_once('=') {
            if key.trim() == name {
                return Some(value.trim().to_owned());
            }
        }
    }
    None
}

pub fn language_cookie(language: &str) -> String {
    format!(
        "{BOOKING_LANGUAGE_COOKIE}={}; Path=/; Max-Age=31536000; SameSite=Lax",
        parse_language(language)
    )
}

pub fn theme_cookie(theme: &str) -> String {
    format!(
        "{BOOKING_APPEARANCE_COOKIE}={}; Path=/; Max-Age=31536000; SameSite=Lax",
        parse_theme(theme)
    )
}

pub fn copy_text<'a>(language: &str, en: &'a str, th: &'a str) -> &'a str {
    if parse_language(language) == "th" {
        th
    } else {
        en
    }
}

pub fn brand_text(language: &str) -> &'static str {
    copy_text(language, "Stay with us", "พักผ่อนกับเรา")
}

pub fn manage_text(language: &str) -> &'static str {
    copy_text(language, "Manage booking", "จัดการการจอง")
}

pub fn footer_text(language: &str) -> &'static str {
    copy_text(
        language,
        "Book directly with the hotel · No account needed",
        "จองตรงกับโรงแรม · ไม่ต้องสมัครสมาชิก",
    )
}

pub fn nav_label(language: &str) -> &'static str {
    copy_text(language, "Booking navigation", "เมนูการจอง")
}

pub fn theme_text(language: &str, key: &str) -> &'static str {
    match key {
        "label" => copy_text(language, "Theme", "ธีม"),
        "system" => copy_text(language, "System", "ตามระบบ"),
        "light" => copy_text(language, "Light", "สว่าง"),
        "dark" => copy_text(language, "Dark", "มืด"),
        _ => "",
    }
}

pub fn directory_text(language: &str, key: &str) -> &'static str {
    match key {
        "eyebrow" => copy_text(
            language,
            "A place for your next chapter",
            "พื้นที่สำหรับเรื่องราวบทใหม่ของคุณ",
        ),
        "title" => copy_text(
            language,
            "Find a stay that feels right.",
            "เลือกการพักผ่อนที่เหมาะกับคุณ",
        ),
        "intro" => copy_text(
            language,
            "Choose a hotel to see available rooms, reserve a stay or manage an existing booking.",
            "เลือกโรงแรมเพื่อดูห้องว่าง จองห้องพัก หรือจัดการการจองเดิม",
        ),
        "hotels" => copy_text(language, "Our hotels", "โรงแรมของเรา"),
        "view" => copy_text(language, "View hotel", "ดูโรงแรม"),
        "empty_title" => copy_text(
            language,
            "Online reservations are not open yet",
            "ยังไม่เปิดรับการจองออนไลน์",
        ),
        "empty_body" => copy_text(
            language,
            "Our hotels will appear here when they are ready to accept direct bookings.",
            "โรงแรมของเราจะแสดงที่นี่เมื่อพร้อมรับการจองตรง",
        ),
        _ => "",
    }
}

pub fn booking_host_allowed(product: Option<&str>) -> bool {
    product == Some("booking")
}

pub fn brand_href(slug: Option<&str>) -> String {
    match slug.filter(|value| !value.is_empty()) {
        Some(slug) => format!("/book/{}", escape(slug)),
        None => "/".to_owned(),
    }
}

pub fn directory_hotel_href(slug: &str, id: &str) -> String {
    format!("/book/{}/{id}", escape(slug), id = escape(id))
}

pub fn directory_manage_href(slug: &str) -> String {
    format!("/book/{}/manage", escape(slug))
}

pub fn directory_links(entry: &DirectoryEntry) -> (String, String) {
    (
        directory_hotel_href(&entry.slug, &entry.id),
        directory_manage_href(&entry.slug),
    )
}

pub fn directory_supported(entry: &DirectoryEntry) -> bool {
    guest_slug(&entry.slug).is_some() && !entry.id.trim().is_empty()
}

pub fn guest_slug(slug: &str) -> Option<String> {
    (!slug.is_empty() && slug != "." && slug != "..").then(|| slug.to_owned())
}

pub fn guest_brand_href(slug: &str) -> String {
    brand_href(guest_slug(slug).as_deref())
}

pub fn guest_manage_href(slug: &str) -> Option<String> {
    guest_slug(slug).as_deref().map(directory_manage_href)
}

pub fn attempt_ok(attempt: &str) -> bool {
    valid_link(attempt)
}

pub fn contact_href(email: &str) -> Option<String> {
    if email.is_empty()
        || email
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        None
    } else {
        Some(format!("mailto:{email}"))
    }
}

pub fn prototype_allowed(production: bool, flag: Option<&str>) -> bool {
    !production && flag == Some("1")
}

pub fn proto_quote_ready(state: &Option<Option<Result<QuoteGrant, BookingError>>>) -> bool {
    matches!(state, Some(Some(Ok(_))))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtoStep {
    Search,
    Review,
    Done,
    Manage,
}

pub fn proto_step_text(step: ProtoStep, language: &str) -> &'static str {
    match step {
        ProtoStep::Search => copy_text(language, "Choose a room", "เลือกห้อง"),
        ProtoStep::Review => copy_text(language, "Review", "ตรวจรายการ"),
        ProtoStep::Done => copy_text(language, "Confirmation", "ยืนยัน"),
        ProtoStep::Manage => copy_text(language, "Manage", "จัดการจอง"),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "bk-head",
            p { class: "bk-eyebrow", "Booking · {slug}" }
            h1 { class: "bk-title", "{title}" }
        }
    }
}

fn fail_block(error: &BookingError, retry: Callback<()>) -> Element {
    if *error == BookingError::Unauthorized {
        rsx! {
            div { class: "bk-signin", role: "alert",
                p { class: "bk-signin-title", "Link not valid" }
                p { class: "bk-muted", "{LINK_TEXT}" }
                button {
                    class: "bk-btn bk-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "bk-load-error",
                p { class: "bk-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "bk-btn bk-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "bk-empty",
            p { class: "bk-empty-title", "{title}" }
            p { class: "bk-muted", "That booking record was not found." }
        }
    }
}

async fn write_cookie(value: String) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Ok(js) = serde_json::to_string(&value) {
            let _ = document::eval(&format!("document.cookie = {js};"))
                .join::<serde_json::Value>()
                .await;
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = value;
    }
}

async fn apply_theme(value: String) {
    #[cfg(target_arch = "wasm32")]
    {
        if let (Ok(theme_js), Ok(cookie_js)) = (
            serde_json::to_string(&value),
            serde_json::to_string(&theme_cookie(&value)),
        ) {
            let _ = document::eval(&format!(
                "document.documentElement.setAttribute('data-theme', {theme_js});document.cookie = {cookie_js} + (location.protocol === 'https:' ? '; Secure' : '');window.dispatchEvent(new Event('erpx-appearance'));"
            ))
            .join::<serde_json::Value>()
            .await;
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = value;
    }
}

fn shell_sync(mut language: Signal<String>, mut theme: Signal<String>) -> Element {
    use_future(move || async move {
        #[cfg(target_arch = "wasm32")]
        {
            let raw = document::eval("return document.cookie;")
                .join::<String>()
                .await
                .unwrap_or_default();
            if let Some(value) = cookie_value(&raw, BOOKING_LANGUAGE_COOKIE) {
                let next = parse_language(&value).to_owned();
                if *language.read() != next {
                    language.set(next);
                }
            }
            if let Some(value) = cookie_value(&raw, BOOKING_APPEARANCE_COOKIE) {
                let next = parse_theme(&value).to_owned();
                if *theme.read() != next {
                    theme.set(next);
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (&mut language, &mut theme);
        }
    });
    use_effect(move || {
        spawn(write_cookie(language_cookie(&language.read())));
    });
    use_effect(move || {
        spawn(apply_theme(parse_theme(&theme.read()).to_owned()));
    });
    rsx! {}
}

fn shell_head(slug: Option<String>, mut language: Signal<String>, mut theme: Signal<String>) -> Element {
    let lang = language.read().clone();
    let current_theme = theme.read().clone();
    let brand = guest_brand_href(slug.as_deref().unwrap_or_default());
    let manage = guest_manage_href(slug.as_deref().unwrap_or_default());
    let manage_label = manage_text(&lang);
    let nav = nav_label(&lang);
    let theme_label = theme_text(&lang, "label");
    let system_label = theme_text(&lang, "system");
    let light_label = theme_text(&lang, "light");
    let dark_label = theme_text(&lang, "dark");
    rsx! {
        nav { class: "bk-shell-nav", aria_label: "{nav}",
            a { class: "bk-shell-brand", href: "{brand}", "{brand_text(&lang)}" }
            if let Some(href) = manage {
                a { href: "{href}", "{manage_label}" }
            }
            label { class: "bk-shell-label", r#for: "bk-lang", "Language / ภาษา" }
            select {
                id: "bk-lang",
                class: "bk-shell-select",
                aria_label: "Language / ภาษา",
                value: "{lang}",
                onchange: move |event| {
                    language.set(parse_language(&event.value()).to_owned());
                },
                option { value: "th", "ไทย" }
                option { value: "en", "English" }
            }
            label { class: "bk-shell-label", r#for: "bk-theme", "{theme_label}" }
            select {
                id: "bk-theme",
                class: "bk-shell-select",
                value: "{current_theme}",
                onchange: move |event| {
                    theme.set(parse_theme(&event.value()).to_owned());
                },
                option { value: "system", "{system_label}" }
                option { value: "light", "{light_label}" }
                option { value: "dark", "{dark_label}" }
            }
        }
    }
}

fn shell_foot(language: &str) -> Element {
    rsx! {
        footer { class: "bk-shell-foot", "{footer_text(language)}" }
    }
}

pub fn guest_layout(
    slug: Option<String>,
    language: Signal<String>,
    theme: Signal<String>,
    body: Element,
) -> Element {
    let slug = slug.filter(|value| !value.is_empty());
    let lang = language.read().clone();
    rsx! {
        div { class: "bk-root",
            style { "{CSS}" }
            {shell_sync(language, theme)}
            {shell_head(slug, language, theme)}
            {body}
            {shell_foot(&lang)}
        }
    }
}

#[component]
fn Gallery(slug: String, images: Vec<HotelImage>, compact: bool, interactive: bool) -> Element {
    let mut shown = use_signal(|| 0usize);
    let valid: Vec<(String, HotelImage)> = images
        .iter()
        .filter_map(|image| media_href(&slug, &image.publication_id).map(|href| (href, image.clone())))
        .collect();
    let index = shown.read().min(valid.len().saturating_sub(1));
    rsx! {
        if let Some((href, image)) = valid.get(index) {
            figure { class: if compact { "bk-gallery bk-gallery-compact" } else { "bk-gallery" },
                img { src: "{href}", alt: "{image.alt}", loading: "lazy" }
                if interactive && valid.len() > 1 {
                    figcaption { class: "bk-gallery-thumbs",
                        for (seen, (_, thumb)) in valid.iter().enumerate() {
                            button {
                                class: "bk-gallery-thumb",
                                r#type: "button",
                                aria_label: format!("View photo {} of {}: {}", seen + 1, valid.len(), thumb.alt),
                                aria_pressed: if seen == index { "true" } else { "false" },
                                onclick: move |_| shown.set(seen),
                                "{seen + 1}"
                            }
                        }
                    }
                }
            }
        }
    }
}

fn hotel_view(record: &HotelRecord, slug: &str) -> Element {
    let hotel = &record.hotel;
    let check = join_bits(&[&hotel.check_in, &hotel.check_out, &hotel.timezone]);
    let contact = match contact_href(&hotel.contact_email) {
        Some(href) => rsx! {
            a { href: "{href}", "{hotel.contact_email}" }
            " · {hotel.contact_phone}"
        },
        None => rsx! {
            "{hotel.contact_email} · {hotel.contact_phone}"
        },
    };
    rsx! {
        div {
            Gallery { slug: slug.to_owned(), images: hotel.images.clone(), compact: false, interactive: true }
            h2 { class: "bk-h2", "{hotel.name}" }
            p { class: "bk-muted", "{hotel.description}" }
            dl { class: "bk-fields",
                div { class: "bk-field", dt { "Address" } dd { "{hotel.address}" } }
                div { class: "bk-field", dt { "Check-in · out" } dd { "{check}" } }
                div { class: "bk-field", dt { "Contact" } dd { {contact} } }
            }
            h3 { class: "bk-h3", "Rooms" }
            div { class: "bk-rows",
                for room in &hotel.rooms {
                    div { class: "bk-row-static",
                        div {
                            Gallery { slug: slug.to_owned(), images: room.images.clone(), compact: true, interactive: true }
                            div { class: "bk-row-title", "{room.type_id}" }
                            div { class: "bk-row-sub", "{room.description}" }
                            if !content_line(room).is_empty() {
                                div { class: "bk-row-sub", "{content_line(room)}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn offer_row_view(quote: &Quote) -> Element {
    let row = offer_row(quote);
    let inclusions = quote
        .lines
        .first()
        .map(|line| line.inclusions.as_str())
        .unwrap_or_default();
    let policy = quote.policy_text.as_deref().unwrap_or_default();
    rsx! {
        div { class: "bk-row-static",
            div {
                div { class: "bk-row-title", "{row.title}" }
                div { class: "bk-row-sub", "{row.sub}" }
                if !inclusions.is_empty() {
                    div { class: "bk-row-sub", "{inclusions}" }
                }
                div { class: "bk-row-sub", "Pay now {money(quote.due_now, &quote.currency)} · Pay at hotel {money(quote.due_at_hotel, &quote.currency)}" }
                if !policy.is_empty() {
                    div { class: "bk-row-sub", "{policy}" }
                }
            }
            div { class: "bk-row-amount", "{row.amount}" }
        }
    }
}

fn night_row_view(line: &QuoteLine, night: &Night, currency: &str) -> Element {
    let (net, service, tax, total) = night_amounts(line.quantity, night);
    rsx! {
        div { class: "bk-row-static",
            div { div { class: "bk-row-sub", "{line.room_name} · {night.date} · {line.quantity} room(s) · Net {money(net, currency)} · Service {money(service, currency)} · Tax {money(tax, currency)}" } }
            div { class: "bk-row-amount", "{money(total, currency)}" }
        }
    }
}

fn quote_view(quote: &Quote) -> Element {
    rsx! {
        div {
            for line in &quote.lines {
                div { class: "bk-row-static",
                    div {
                        div { class: "bk-row-title", "{line.room_name} · {line.rate_name}" }
                        div { class: "bk-row-sub", "{line.arrival} to {line.departure} · {line.quantity} room(s)" }
                        if !line.inclusions.is_empty() {
                            div { class: "bk-row-sub", "{line.inclusions}" }
                        }
                    }
                    div { class: "bk-row-amount", "{money(line.total, &quote.currency)}" }
                }
                div { class: "bk-rows",
                    for night in &line.nights {
                        {night_row_view(line, night, &quote.currency)}
                    }
                }
            }
            dl { class: "bk-fields",
                div { class: "bk-field", dt { "Total" } dd { "{money(quote.total, &quote.currency)}" } }
                div { class: "bk-field", dt { "Pay now" } dd { "{money(quote.due_now, &quote.currency)}" } }
                div { class: "bk-field", dt { "Pay at hotel" } dd { "{money(quote.due_at_hotel, &quote.currency)}" } }
            }
            if let Some(policy) = &quote.policy_text {
                p { class: "bk-muted", "{policy}" }
            }
            p { class: "bk-muted", "Availability is checked again when you confirm. Searching does not hold a room." }
        }
    }
}

fn receipt_view(receipt: &Receipt, slug: &str, quote: Option<&Quote>) -> Element {
    let title = match receipt.state.as_str() {
        "payment_pending" => "Waiting for payment",
        "confirmed" => "Booking confirmed",
        "expired" => "Payment period expired",
        "refund_review" => "Payment needs review",
        _ => "Booking cancelled",
    };
    let note = match receipt.state.as_str() {
        "payment_pending" => "Your room is held for 30 minutes. Complete payment in Stripe Checkout.",
        "confirmed" if receipt.payment_state == "received" => "Payment confirmed. A confirmation email is on the way.",
        "confirmed" => "Your room is reserved. Pay the balance at the hotel.",
        _ => "The reservation is no longer held. Contact the hotel for help.",
    };
    rsx! {
        div {
            h3 { class: "bk-h3", "{title} · {receipt.number}" }
            dl { class: "bk-fields",
                div { class: "bk-field", dt { "Hotel" } dd { "{receipt.hotel_name}" } }
                div { class: "bk-field", dt { "Guest" } dd { "{receipt.guest_name} · {receipt.guest_email}" } }
                div { class: "bk-field", dt { "State" } dd { "{receipt.state} · {receipt.payment_state}" } }
                div { class: "bk-field", dt { "Total" } dd { "{money(receipt.total, &receipt.currency)}" } }
                if let Some(refund) = &receipt.refund_state {
                    div { class: "bk-field", dt { "Refund" } dd { "{refund}" } }
                }
            }
            p { class: "bk-muted", "{note}" }
            div { class: "bk-actions",
                if let Some(url) = &receipt.checkout_url {
                    a { class: "bk-btn", href: "{url}", "Continue to secure payment" }
                }
                if !receipt.management_token.is_empty() {
                    a { class: "bk-btn bk-btn-ghost", href: "{manage_href(slug, &receipt.management_token)}", "Manage booking" }
                }
            }
            if let Some(quoted) = quote {
                {quote_view(quoted)}
            }
        }
    }
}

fn payment_view(status: &PaymentStatus, slug: &str) -> Element {
    rsx! {
        h3 { class: "bk-h3", "{pay_title(status)} · {status.number}" }
        p { class: "bk-muted", "{pay_note(status)}" }
        dl { class: "bk-fields",
            div { class: "bk-field", dt { "Booking" } dd { "{status.number}" } }
            div { class: "bk-field", dt { "Hotel" } dd { "{status.hotel_name}" } }
            div { class: "bk-field", dt { "Payment" } dd { "{status.state} · {status.payment_state}" } }
            if let Some(refund) = &status.refund_state {
                div { class: "bk-field", dt { "Refund" } dd { "{refund}" } }
            }
            if let Some(url) = &status.checkout_url {
                div { class: "bk-field", dt { "Checkout" } dd { a { href: "{url}", "Continue to payment" } } }
            }
            if let Some(token) = &status.management_token {
                if !token.is_empty() {
                    div { class: "bk-field", dt { "Manage" } dd { a { href: "{manage_href(slug, token)}", "Manage booking" } } }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EditDraft {
    stay_id: String,
    arrival: String,
    departure: String,
    rate_id: String,
    type_id: String,
}

#[derive(Clone, PartialEq, Eq)]
struct ConfirmCall {
    kind: ChangeKind,
    proposal_token: String,
    version: i64,
    key: String,
    booking_id: String,
    booking_number: String,
    refund: i64,
    replayed: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct CancelCall {
    key: String,
    version: i64,
    booking_id: String,
    booking_number: String,
}

fn drafts_for(
    booking: &ManagedBooking,
    selected: &[String],
    _kind: ChangeKind,
) -> Vec<EditDraft> {
    let mut drafts = Vec::new();
    for room in &booking.rooms {
        if !selected.contains(&room.id) {
            continue;
        }
        let rate = booking.editable_rates.iter().find(|seen| seen.id == room.rate_id);
        drafts.push(EditDraft {
            stay_id: room.id.clone(),
            arrival: room.arrival.clone(),
            departure: room.departure.clone(),
            rate_id: rate.map_or_else(|| room.rate_id.clone(), |seen| seen.id.clone()),
            type_id: rate.map_or_else(|| room.type_id.clone(), |seen| seen.type_id.clone()),
        });
    }
    drafts
}

fn drafts_dirty(baseline: &[EditDraft], drafts: &[EditDraft]) -> bool {
    baseline != drafts
}

fn rate_for(booking: &ManagedBooking, draft: &EditDraft) -> ManageRate {
    booking
        .editable_rates
        .iter()
        .find(|seen| seen.id == draft.rate_id)
        .cloned()
        .unwrap_or_else(|| ManageRate {
            id: draft.rate_id.clone(),
            type_id: draft.type_id.clone(),
            name: String::new(),
            room_name: String::new(),
        })
}

#[derive(Clone)]
struct BookPort(Arc<dyn BookingPort>);

impl PartialEq for BookPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn ManagePanel(
    port: BookPort,
    token: String,
    booking: ManagedBooking,
    refresh: Callback<()>,
    open_doc: Callback<String>,
) -> Element {
    ManageDetail(port.0, token, booking, refresh, open_doc)
}

#[allow(non_snake_case)]
fn ManageDetail(
    port: Arc<dyn BookingPort>,
    token: String,
    booking: ManagedBooking,
    refresh: Callback<()>,
    open_doc: Callback<String>,
) -> Element {
    let mut selected = use_signal(Vec::<String>::new);
    let mut editor = use_signal(|| None::<ChangeKind>);
    let mut drafts = use_signal(Vec::<EditDraft>::new);
    let mut baseline = use_signal(Vec::<EditDraft>::new);
    let mut discard_armed = use_signal(|| false);
    let mut local_error = use_signal(|| None::<String>);
    let mut quote_intent = use_signal(|| None::<(ChangeKind, Vec<EditRoom>)>);
    let mut live_ctx = use_signal(|| (port.clone(), booking_scope(&port, &token, &booking.id)));
    let scope_now = booking_scope(&port, &token, &booking.id);
    if !Arc::ptr_eq(&live_ctx.peek().0, &port) || live_ctx.peek().1 != scope_now {
        live_ctx.set((port.clone(), scope_now.clone()));
    }
    let quote_token = token.clone();
    let quote_res = use_resource(move || {
        let quote_token = quote_token.clone();
        async move {
            let (p, scope) = live_ctx.read().clone();
            let want = quote_intent.read().clone();
            match want {
                Some((kind, items)) => {
                    (scope, Some(p.change_quote(&quote_token, kind, &items).await))
                }
                None => (scope, None),
            }
        }
    });
    let mut confirm_intent = use_signal(|| None::<ConfirmCall>);
    let mut confirm_pending = use_signal(|| None::<ConfirmCall>);
    let mut history_for = use_signal(|| None::<String>);
    let mut cancel_for = use_signal(|| None::<String>);
    let mut pending_for = use_signal(|| None::<String>);
    let clock = use_signal(|| now_ms());
    let mut clock_tick = clock;
    use_future(move || async move {
        loop {
            clock_tick.set(clock_now().await);
            wait_ms(5_000).await;
        }
    });
    let confirm_token = token.clone();
    let confirm_res = use_resource(move || {
        let confirm_token = confirm_token.clone();
        async move {
            let (p, scope) = live_ctx.read().clone();
            let want = confirm_intent.read().clone();
            match want {
                Some(call) => (
                    scope,
                    Some(
                        p.change_confirm(
                            &confirm_token,
                            call.kind,
                            &call.proposal_token,
                            call.version,
                            &call.key,
                            &call.booking_id,
                            &call.booking_number,
                        )
                        .await,
                    ),
                ),
                None => (scope, None),
            }
        }
    });
    let mut pending_intent = use_signal(|| None::<String>);
    let pending_hotel = booking.hotel_id.clone();
    let pending_res = use_resource(move || {
        let pending_hotel = pending_hotel.clone();
        async move {
            let (p, scope) = live_ctx.read().clone();
            let want = pending_intent.read().clone();
            match want {
                Some(attempt) => (
                    scope,
                    Some(p.payment_status(&attempt, Some(&pending_hotel)).await),
                ),
                None => (scope, None),
            }
        }
    });
    let mut cancel_intent = use_signal(|| None::<CancelCall>);
    let mut cancel_pending = use_signal(|| None::<CancelCall>);
    let mut cancel_armed = use_signal(|| false);
    let cancel_token = token.clone();
    let cancel_res = use_resource(move || {
        let cancel_token = cancel_token.clone();
        async move {
            let (p, scope) = live_ctx.read().clone();
            let want = cancel_intent.read().clone();
            match want {
                Some(call) => (
                    scope,
                    Some(
                        p.cancel_booking(
                            &cancel_token,
                            &call.key,
                            call.version,
                            &call.booking_id,
                            &call.booking_number,
                        )
                        .await,
                    ),
                ),
                None => (scope, None),
            }
        }
    });
    let quote_got = quote_res.read();
    let quote_state = scoped_state((*quote_got).as_ref(), &scope_now);
    let confirm_got = confirm_res.read();
    let confirm_state = scoped_state((*confirm_got).as_ref(), &scope_now);
    let proposal: Option<ChangeQuote> = match quote_state {
        Some(Ok(quoted)) => proposal_for(quoted, &booking).cloned(),
        _ => None,
    };
    let receipt: Option<ChangeReceipt> = match confirm_state {
        Some(Ok(done)) => change_for(done, &booking).cloned(),
        _ => None,
    };
    let quote_error: Option<BookingError> = match quote_state {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let confirm_error: Option<BookingError> = match confirm_state {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let pending_call = confirm_pending.read().clone();
    let pending_got = pending_res.read();
    let pending_state = scoped_state((*pending_got).as_ref(), &scope_now);
    let pending_raw: Option<PaymentStatus> = match pending_state {
        Some(Ok(Some(status))) => Some(status.clone()),
        _ => None,
    };
    let pending_pinned: Option<PaymentStatus> = pending_raw
        .as_ref()
        .and_then(|status| pending_status(&booking, status))
        .cloned();
    let pending_mismatch = pending_raw.is_some() && pending_pinned.is_none();
    let pending_missing = matches!(pending_state, Some(Ok(None)));
    let pending_error: Option<BookingError> = match pending_state {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let pending_waiting = pending_intent.read().is_some() && pending_res.pending();
    let quote_waiting = quote_intent.read().is_some() && quote_res.pending();
    let confirm_waiting = confirm_intent.read().is_some() && confirm_res.pending();
    let cancel_got = cancel_res.read();
    let cancel_state = scoped_state((*cancel_got).as_ref(), &scope_now);
    let cancel_receipt: Option<ChangeReceipt> = match cancel_state {
        Some(Ok(done)) => change_for(done, &booking).cloned(),
        _ => None,
    };
    let cancel_error: Option<BookingError> = match cancel_state {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let cancel_waiting = cancel_intent.read().is_some() && cancel_res.pending();
    let cancel_armed_now = cancel_armed.read().clone();
    let confirm_scope = scope_now.clone();
    use_effect(move || {
        let got = confirm_res.read();
        let Some(Ok(done)) = scoped_state((*got).as_ref(), &confirm_scope) else {
            return;
        };
        let key = receipt_key(done);
        if history_for.read().as_deref() == Some(key.as_str()) {
            return;
        }
        history_for.set(Some(key));
        refresh.call(());
    });
    let cancel_scope = scope_now.clone();
    use_effect(move || {
        let got = cancel_res.read();
        let Some(Ok(done)) = scoped_state((*got).as_ref(), &cancel_scope) else {
            return;
        };
        let key = receipt_key(done);
        if cancel_for.read().as_deref() == Some(key.as_str()) {
            return;
        }
        cancel_for.set(Some(key));
        refresh.call(());
    });
    let booking_for_pending_key = booking.clone();
    let pending_scope = scope_now.clone();
    use_effect(move || {
        let got = pending_res.read();
        let Some(Ok(Some(status))) = scoped_state((*got).as_ref(), &pending_scope) else {
            return;
        };
        let Some(key) = pending_key(&booking_for_pending_key, status) else {
            return;
        };
        if pending_for.read().as_deref() == Some(key.as_str()) {
            return;
        }
        pending_for.set(Some(key));
        refresh.call(());
    });
    let busy = quote_waiting || confirm_waiting || pending_waiting || cancel_waiting;
    let stale_refresh = confirm_error.as_ref().is_some_and(|error| {
        confirm_refresh(
            error,
            pending_call.as_ref().is_some_and(|call| call.replayed),
        )
    });
    let cancel_conflict = matches!(cancel_error, Some(BookingError::Conflict(_)));
    let confirm_definitive = confirm_error.as_ref().is_some_and(definitive);
    let cancel_definitive = cancel_error.as_ref().is_some_and(definitive);
    let now_now = *clock.read();
    let proposal_is_expired = proposal
        .as_ref()
        .is_some_and(|quoted| proposal_expired(quoted.expires_at, now_now));
    let editor_now = editor.read().clone();
    let toggle = Callback::new(move |id: String| {
        let mut next = selected.read().clone();
        if next.contains(&id) {
            next.retain(|seen| seen != &id);
        } else {
            next.push(id);
        }
        selected.set(next);
        local_error.set(None);
    });
    let booking_for_open = booking.clone();
    let on_open_change = Callback::new(move |_: ()| {
        let next = drafts_for(
            &booking_for_open,
            &selected.read(),
            ChangeKind::Change,
        );
        baseline.set(next.clone());
        discard_armed.set(false);
        drafts.set(next);
        editor.set(Some(ChangeKind::Change));
        quote_intent.set(None);
        local_error.set(None);
        let mut r = quote_res;
        r.restart();
    });
    let booking_for_cancel = booking.clone();
    let on_open_cancel = Callback::new(move |_: ()| {
        let next = drafts_for(
            &booking_for_cancel,
            &selected.read(),
            ChangeKind::Cancel,
        );
        baseline.set(next.clone());
        discard_armed.set(false);
        drafts.set(next);
        editor.set(Some(ChangeKind::Cancel));
        quote_intent.set(None);
        local_error.set(None);
        let mut r = quote_res;
        r.restart();
    });
    let booking_for_review = booking.clone();
    let on_review = Callback::new(move |_: ()| {
        let Some(kind) = editor_now else {
            return;
        };
        let mut items: Vec<EditRoom> = Vec::new();
        for draft in drafts.read().iter() {
            if kind == ChangeKind::Cancel {
                items.push(EditRoom {
                    stay_id: draft.stay_id.clone(),
                    room: None,
                });
                continue;
            }
            let room = booking_for_review.rooms.iter().find(|seen| seen.id == draft.stay_id);
            let Some(room) = room else {
                local_error.set(Some("Choose a room and rate from the offers.".to_owned()));
                return;
            };
            let rate = rate_for(&booking_for_review, draft);
            match edit_of(room, &rate, &draft.arrival, &draft.departure) {
                Ok(edit) => {
                    match check_edit_bounds(
                        room,
                        &edit,
                        booking_for_review.purchases.new_work,
                    ) {
                        Ok(()) => items.push(edit),
                        Err(error) => {
                            local_error.set(Some(error_line(&error)));
                            return;
                        }
                    }
                }
                Err(error) => {
                    local_error.set(Some(error_line(&error)));
                    return;
                }
            }
        }
        if items.is_empty() {
            local_error.set(Some(
                if kind == ChangeKind::Cancel {
                    "Choose at least one room to cancel.".to_owned()
                } else {
                    "Choose a room and rate from the offers.".to_owned()
                },
            ));
            return;
        }
        local_error.set(None);
        quote_intent.set(Some((kind, items)));
        let mut r = quote_res;
        r.restart();
    });
    let proposal_for_confirm = proposal.clone();
    let booking_for_confirm = booking.clone();
    let clock_for_confirm = clock;
    let on_confirm = Callback::new(move |_: ()| {
        let waiting_now = confirm_intent.read().is_some() && confirm_res.pending();
        if !submit_ok(waiting_now) {
            return;
        }
        let Some(quoted) = proposal_for_confirm.clone() else {
            local_error.set(Some("Review a new proposal.".to_owned()));
            return;
        };
        if proposal_expired(quoted.expires_at, *clock_for_confirm.read()) {
            local_error.set(Some(
                "This proposal has expired. Go back and review a new proposal.".to_owned(),
            ));
            return;
        }
        let call = match confirm_pending.read().clone() {
            Some(mut existing) => {
                if existing.kind != quoted.kind
                    || existing.proposal_token != quoted.token
                    || existing.version != quoted.version
                    || existing.booking_id != booking_for_confirm.id
                    || existing.booking_number != booking_for_confirm.number
                {
                    local_error.set(Some(
                        "Recover the original booking action before confirming different changes."
                            .to_owned(),
                    ));
                    return;
                }
                existing.replayed = true;
                existing
            }
            None => match new_intent_nonce().and_then(|nonce| uuid_key(&nonce)) {
                Some(key) => ConfirmCall {
                    kind: quoted.kind,
                    proposal_token: quoted.token.clone(),
                    version: quoted.version,
                    key,
                    booking_id: booking_for_confirm.id.clone(),
                    booking_number: booking_for_confirm.number.clone(),
                    refund: quoted.refund,
                    replayed: false,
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
        confirm_pending.set(Some(call.clone()));
        confirm_intent.set(Some(call));
        let mut r = confirm_res;
        r.restart();
    });
    let on_recover_confirm = Callback::new(move |_: ()| {
        let waiting_now = confirm_intent.read().is_some() && confirm_res.pending();
        if !submit_ok(waiting_now) {
            return;
        }
        let Some(mut call) = confirm_pending.read().clone() else {
            return;
        };
        call.replayed = true;
        local_error.set(None);
        confirm_pending.set(Some(call.clone()));
        confirm_intent.set(Some(call));
        let mut r = confirm_res;
        r.restart();
    });
    let on_discard_confirm = Callback::new(move |_: ()| {
        confirm_pending.set(None);
        confirm_intent.set(None);
        local_error.set(None);
        let mut r = confirm_res;
        r.restart();
    });
    let on_back = Callback::new(move |_: ()| {
        quote_intent.set(None);
        let mut r = quote_res;
        r.restart();
    });
    let on_close_editor = Callback::new(move |_: ()| {
        editor.set(None);
        drafts.set(Vec::new());
        baseline.set(Vec::new());
        discard_armed.set(false);
        quote_intent.set(None);
        local_error.set(None);
        let mut r = quote_res;
        r.restart();
    });
    let on_close_request = Callback::new(move |_: ()| {
        if drafts_dirty(&baseline.read(), &drafts.read()) {
            discard_armed.set(true);
            return;
        }
        editor.set(None);
        drafts.set(Vec::new());
        baseline.set(Vec::new());
        discard_armed.set(false);
        quote_intent.set(None);
        local_error.set(None);
        let mut r = quote_res;
        r.restart();
    });
    let on_keep_editing = Callback::new(move |_: ()| {
        discard_armed.set(false);
    });
    let on_close_keep_confirmation = Callback::new(move |_: ()| {
        editor.set(None);
        drafts.set(Vec::new());
        baseline.set(Vec::new());
        discard_armed.set(false);
        quote_intent.set(None);
        local_error.set(None);
        let mut r = quote_res;
        r.restart();
    });
    let on_refresh_close = Callback::new(move |_: ()| {
        confirm_pending.set(None);
        confirm_intent.set(None);
        quote_intent.set(None);
        pending_intent.set(None);
        cancel_pending.set(None);
        cancel_intent.set(None);
        cancel_armed.set(false);
        editor.set(None);
        drafts.set(Vec::new());
        baseline.set(Vec::new());
        discard_armed.set(false);
        selected.set(Vec::new());
        local_error.set(None);
        let mut a = confirm_res;
        a.restart();
        let mut b = quote_res;
        b.restart();
        let mut c = pending_res;
        c.restart();
        let mut d = cancel_res;
        d.restart();
        refresh.call(());
    });
    let booking_for_pending = booking.clone();
    let on_pending_refresh = Callback::new(move |_: ()| {
        if let Some(attempt) = pending_attempt(&booking_for_pending) {
            local_error.set(None);
            pending_intent.set(Some(attempt.to_owned()));
            let mut r = pending_res;
            r.restart();
        }
    });
    let on_arm_cancel_all = Callback::new(move |_: ()| {
        local_error.set(None);
        cancel_armed.set(true);
    });
    let on_disarm_cancel_all = Callback::new(move |_: ()| {
        cancel_armed.set(false);
    });
    let booking_for_cancel_all = booking.clone();
    let on_cancel_all = Callback::new(move |_: ()| {
        let waiting_now = cancel_intent.read().is_some() && cancel_res.pending();
        if !submit_ok(waiting_now) {
            return;
        }
        let call = match cancel_pending.read().clone() {
            Some(existing) => {
                if existing.booking_id != booking_for_cancel_all.id
                    || existing.booking_number != booking_for_cancel_all.number
                    || existing.version != booking_for_cancel_all.version
                {
                    local_error.set(Some(
                        "Recover the original cancellation before cancelling again."
                            .to_owned(),
                    ));
                    return;
                }
                existing
            }
            None => match new_intent_nonce().and_then(|nonce| uuid_key(&nonce)) {
                Some(key) => CancelCall {
                    key,
                    version: booking_for_cancel_all.version,
                    booking_id: booking_for_cancel_all.id.clone(),
                    booking_number: booking_for_cancel_all.number.clone(),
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
        cancel_armed.set(false);
        cancel_pending.set(Some(call.clone()));
        cancel_intent.set(Some(call));
        let mut r = cancel_res;
        r.restart();
    });
    let on_recover_cancel = Callback::new(move |_: ()| {
        let waiting_now = cancel_intent.read().is_some() && cancel_res.pending();
        if !submit_ok(waiting_now) {
            return;
        }
        let Some(call) = cancel_pending.read().clone() else {
            return;
        };
        local_error.set(None);
        cancel_intent.set(Some(call));
        let mut r = cancel_res;
        r.restart();
    });
    let on_discard_cancel = Callback::new(move |_: ()| {
        cancel_pending.set(None);
        cancel_intent.set(None);
        local_error.set(None);
        let mut r = cancel_res;
        r.restart();
    });
    let revoked_scope = scope_now.clone();
    let on_revoked = on_refresh_close;
    use_effect(move || {
        let quote_got = quote_res.read();
        let quote_bad = match scoped_state((*quote_got).as_ref(), &revoked_scope) {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        let confirm_got = confirm_res.read();
        let confirm_bad = match scoped_state((*confirm_got).as_ref(), &revoked_scope) {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        let cancel_got = cancel_res.read();
        let cancel_bad = match scoped_state((*cancel_got).as_ref(), &revoked_scope) {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if write_revoked(&quote_bad, &confirm_bad, &cancel_bad) {
            on_revoked.call(());
        }
    });
    let selected_now = selected.read().clone();
    let drafts_now = drafts.read().clone();
    let dirty_now = drafts_dirty(&baseline.read(), &drafts_now);
    let discard_armed_now = *discard_armed.read();
    let error_now = local_error.read().clone();
    let can_change_now = can_change(&booking, &selected_now);
    let can_cancel = booking.purchases.settle_existing;
    let cancel_all_now = can_cancel_all(&booking);
    let cancel_pending_now = cancel_pending.read().clone();
    let blocked =
        busy || pending_call.is_some() || booking.pending_change.is_some() || cancel_pending_now.is_some();
    let draft_bounds: Vec<(String, String, String, String)> = drafts_now
        .iter()
        .map(|draft| {
            let room = booking.rooms.iter().find(|seen| seen.id == draft.stay_id);
            let arrival_min = if booking.purchases.new_work {
                String::new()
            } else {
                room.map(|seen| seen.arrival.clone()).unwrap_or_default()
            };
            let departure_max = if booking.purchases.new_work {
                String::new()
            } else {
                room.map(|seen| seen.departure.clone()).unwrap_or_default()
            };
            (
                arrival_min,
                plus_days(&draft.departure, -1).unwrap_or_default(),
                plus_days(&draft.arrival, 1).unwrap_or_default(),
                departure_max,
            )
        })
        .collect();
    rsx! {
        div {
            h2 { class: "bk-h2", "{booking.number} · {booking.hotel_name}" }
            p { class: "bk-muted", "{join_bits(&[&booking.state, &booking.payment_state])}" }
            if let Some(label) = purchase_label(&booking.purchases) {
                p { class: "bk-notice", "{label}" }
            }
            if pending_attempt(&booking).is_some() {
                div { class: "bk-notice",
                    p { "Your original booking remains confirmed while the change awaits payment." }
                    if let Some(status) = &pending_pinned {
                        dl { class: "bk-fields",
                            div { class: "bk-field", dt { "Booking" } dd { "{status.number}" } }
                            div { class: "bk-field", dt { "Payment" } dd { "{status.state} · {status.payment_state}" } }
                            if let Some(refund) = &status.refund_state {
                                div { class: "bk-field", dt { "Refund" } dd { "{refund}" } }
                            }
                            if let Some(url) = pending_checkout(status, &booking) {
                                div { class: "bk-field", dt { "Checkout" } dd { a { href: "{url}", "Continue to payment" } } }
                            }
                        }
                        p { class: "bk-muted", "Refresh the booking to see the updated stay." }
                    }
                    if pending_missing {
                        p { "That payment attempt was not found." }
                    }
                    if pending_mismatch {
                        p { class: "bk-error", role: "alert", "Payment status unavailable" }
                    }
                    if let Some(error) = &pending_error {
                        p { class: "bk-error", role: "alert", "{error_line(error)}" }
                    }
                    button {
                        class: "bk-btn bk-btn-ghost",
                        disabled: pending_waiting,
                        onclick: move |_| on_pending_refresh.call(()),
                        if pending_waiting {
                            "Refreshing…"
                        } else {
                            "Refresh payment status"
                        }
                    }
                }
            }
            dl { class: "bk-fields",
                div { class: "bk-field", dt { "Guest" } dd { "{booking.guest_name}" } }
                div { class: "bk-field", dt { "Email" } dd { "{booking.guest_email}" } }
                div { class: "bk-field", dt { "Total" } dd { "{money(booking.total, &booking.currency)}" } }
                div { class: "bk-field", dt { "Due at hotel" } dd { "{money(booking.due_at_hotel, &booking.currency)}" } }
                if let Some(refund) = &booking.refund_state {
                    div { class: "bk-field", dt { "Refund" } dd { "{refund}" } }
                }
            }
            if let Some(done) = &receipt {
                div { class: "bk-notice", role: "status",
                    if let Some(url) = checkout_continuation(done, &booking) {
                        p { "Complete the additional payment to apply your change. Your original booking remains confirmed." }
                        a { class: "bk-btn", href: "{url}", "Continue to additional payment" }
                    } else if done.attempt_token.is_some() {
                        p { "Your booking has been updated. Refresh the booking to continue payment there if it is still pending." }
                    } else if pending_call.as_ref().is_some_and(|call| call.refund > 0) {
                        p { "Your booking has been updated. The refund request is awaiting independent approval." }
                    } else {
                        p { "Your booking has been updated." }
                    }
                    button {
                        class: "bk-btn bk-btn-ghost",
                        onclick: move |_| on_refresh_close.call(()),
                        "Refresh booking"
                    }
                }
            }
            if pending_call.is_some() && receipt.is_none() {
                div { class: "bk-notice", role: "alert",
                    if stale_refresh {
                        p { "The booking changed since this proposal. Refresh the booking and review a new proposal before confirming again." }
                        button {
                            class: "bk-btn bk-btn-ghost",
                            onclick: move |_| on_refresh_close.call(()),
                            "Refresh booking"
                        }
                    } else if confirm_definitive {
                        p { "Your original confirmation was rejected. Discard it to review new changes." }
                        button {
                            class: "bk-btn bk-btn-ghost",
                            onclick: move |_| on_discard_confirm.call(()),
                            "Discard and start over"
                        }
                    } else {
                        p { "The result of your original confirmation is uncertain. Recover it before making other changes." }
                        button {
                            class: "bk-btn bk-btn-ghost",
                            disabled: confirm_waiting,
                            onclick: move |_| on_recover_confirm.call(()),
                            "Recover original confirmation"
                        }
                    }
                }
            }
            if let Some(_done) = &cancel_receipt {
                div { class: "bk-notice", role: "status",
                    p { "Your booking has been cancelled." }
                    button {
                        class: "bk-btn bk-btn-ghost",
                        onclick: move |_| on_refresh_close.call(()),
                        "Refresh booking"
                    }
                }
            }
            if cancel_pending_now.is_some() && cancel_receipt.is_none() {
                div { class: "bk-notice", role: "alert",
                    if cancel_conflict {
                        p { "The booking changed since this cancellation. Refresh the booking before cancelling again." }
                        button {
                            class: "bk-btn bk-btn-ghost",
                            onclick: move |_| on_refresh_close.call(()),
                            "Refresh booking"
                        }
                    } else if cancel_definitive {
                        p { "Your original cancellation was rejected. Discard it before trying again." }
                        button {
                            class: "bk-btn bk-btn-ghost",
                            onclick: move |_| on_discard_cancel.call(()),
                            "Discard and start over"
                        }
                    } else {
                        p { "The result of your original cancellation is uncertain. Recover it before making other changes." }
                        button {
                            class: "bk-btn bk-btn-ghost",
                            disabled: cancel_waiting,
                            onclick: move |_| on_recover_cancel.call(()),
                            "Recover original cancellation"
                        }
                    }
                }
            }
            if let Some(error) = &cancel_error {
                div {
                    p { class: "bk-error", role: "alert", "{error_line(error)}" }
                    if definitive(error) {
                        button {
                            class: "bk-btn bk-btn-ghost",
                            onclick: move |_| on_discard_cancel.call(()),
                            "Discard and start over"
                        }
                    }
                    if cancel_conflict {
                        button {
                            class: "bk-btn bk-btn-ghost",
                            onclick: move |_| on_refresh_close.call(()),
                            "Refresh booking"
                        }
                    }
                }
            }
            if let Some(message) = &error_now {
                p { class: "bk-error", role: "alert", "{message}" }
            }
            if let Some(error) = &confirm_error {
                div {
                    p { class: "bk-error", role: "alert", "{error_line(error)}" }
                    if definitive(error) {
                        button {
                            class: "bk-btn bk-btn-ghost",
                            onclick: move |_| on_discard_confirm.call(()),
                            "Discard and start over"
                        }
                    }
                    if stale_refresh {
                        button {
                            class: "bk-btn bk-btn-ghost",
                            onclick: move |_| on_refresh_close.call(()),
                            "Refresh booking"
                        }
                    }
                }
            }
            h3 { class: "bk-h3", "Rooms" }
            div { class: "bk-rows",
                for room in &booking.rooms {
                    div { class: "bk-row-static",
                        div { class: "bk-check",
                            input {
                                r#type: "checkbox",
                                aria_label: "Select {room.room_name}",
                                checked: selected_now.contains(&room.id),
                                disabled: room.state != "reserved" || booking.pending_change.is_some() || pending_call.is_some(),
                                onchange: {
                                    let id = room.id.clone();
                                    move |_| toggle.call(id.clone())
                                },
                            }
                            div {
                                div { class: "bk-row-title", "{room.room_name}" }
                                div { class: "bk-row-sub", "{room.arrival} to {room.departure} · {room.state}" }
                                div { class: "bk-row-sub", "{room.adults} adult(s) · {room.child_ages.len()} child(ren)" }
                                div { class: "bk-row-sub", "{money(nights_total(room), &booking.currency)}" }
                                p { class: "bk-muted", "{policy_line(room)}" }
                            }
                        }
                    }
                }
            }
            if cancel_armed_now && editor_now.is_none() && receipt.is_none() && cancel_receipt.is_none() {
                div { class: "bk-notice", role: "alert",
                    p { "Cancel the entire booking? Reserved rooms will be cancelled according to their accepted cancellation terms." }
                    div { class: "bk-actions",
                        button {
                            class: "bk-btn bk-btn-ghost",
                            onclick: move |_| on_disarm_cancel_all.call(()),
                            "Keep booking"
                        }
                        button {
                            class: "bk-btn",
                            disabled: cancel_waiting,
                            onclick: move |_| on_cancel_all.call(()),
                            if cancel_waiting {
                                "Cancelling…"
                            } else {
                                "Cancel entire booking"
                            }
                        }
                    }
                }
            }
            if editor_now.is_none() && receipt.is_none() && cancel_receipt.is_none() && !cancel_armed_now {
                div { class: "bk-actions",
                    button {
                        class: "bk-btn",
                        disabled: blocked || !can_change_now,
                        onclick: move |_| on_open_change.call(()),
                        "Change selected rooms"
                    }
                    button {
                        class: "bk-btn bk-btn-ghost",
                        disabled: blocked || selected_now.is_empty() || !can_cancel,
                        onclick: move |_| on_open_cancel.call(()),
                        "Cancel selected rooms"
                    }
                    button {
                        class: "bk-btn bk-btn-ghost",
                        disabled: blocked || !cancel_all_now,
                        onclick: move |_| on_arm_cancel_all.call(()),
                        "Cancel entire booking"
                    }
                    button {
                        class: "bk-btn bk-btn-ghost",
                        disabled: busy,
                        onclick: move |_| refresh.call(()),
                        "Refresh booking"
                    }
                }
            }
            if editor_now.is_some() && receipt.is_none() {
                if let Some(quoted) = &proposal {
                    p { class: "bk-muted", "Review the changes before confirming. Your original booking remains confirmed until any additional payment succeeds." }
                    for item in &quoted.items {
                        div { key: "{item.stay_id}",
                            h4 { class: "bk-h3", "{booking.rooms.iter().find(|seen| seen.id == item.stay_id).map(|seen| seen.room_name.as_str()).unwrap_or(item.stay_id.as_str())}" }
                            if let Some(line_quote) = &item.quote {
                                {quote_view(line_quote)}
                            } else {
                                p { class: "bk-muted", "Cancel room · {money(item.old_total, &booking.currency)}" }
                            }
                            dl { class: "bk-fields",
                                div { class: "bk-field", dt { "Fee" } dd { "{money(item.fee, &booking.currency)}" } }
                                div { class: "bk-field", dt { "Additional payment" } dd { "{money(item.due_now, &booking.currency)}" } }
                                div { class: "bk-field", dt { "Refund to request" } dd { "{money(item.refund, &booking.currency)}" } }
                                div { class: "bk-field", dt { "Pay at hotel after this change" } dd { "{money(item.due_at_hotel, &booking.currency)}" } }
                            }
                        }
                    }
                    dl { class: "bk-fields",
                        div { class: "bk-field", dt { "Cancellation fee" } dd { "{money(quoted.fee, &booking.currency)}" } }
                        div { class: "bk-field", dt { "Pay at hotel after this change" } dd { "{money(change_due_at_hotel(quoted), &booking.currency)}" } }
                        div { class: "bk-field", dt { "Additional payment" } dd { "{money(quoted.due_now, &booking.currency)}" } }
                        div { class: "bk-field", dt { "Refund to request" } dd { "{money(quoted.refund, &booking.currency)}" } }
                    }
                    p { class: "bk-muted", "Refunds need independent approval. Cancelled rooms are released immediately." }
                    if proposal_is_expired {
                        p { class: "bk-error", role: "alert", "This proposal has expired. Go back and review a new proposal." }
                    }
                    if let Some(error) = &quote_error {
                        p { class: "bk-error", role: "alert", "{error_line(error)}" }
                    }
                    div { class: "bk-actions",
                        button {
                            class: "bk-btn bk-btn-ghost",
                            disabled: confirm_waiting || pending_call.is_some(),
                            onclick: move |_| on_back.call(()),
                            "Back"
                        }
                        button {
                            class: "bk-btn",
                            disabled: confirm_waiting || pending_call.is_some() || proposal_is_expired,
                            onclick: move |_| on_confirm.call(()),
                            if confirm_waiting {
                                "Confirming…"
                            } else {
                                "Confirm changes"
                            }
                        }
                        if pending_call.is_some() {
                            button {
                                class: "bk-btn bk-btn-ghost",
                                disabled: confirm_waiting,
                                onclick: move |_| on_close_keep_confirmation.call(()),
                                "Close and keep confirmation"
                            }
                        }
                    }
                } else {
                    if quote_waiting {
                        p { class: "bk-muted", role: "status", "Loading…" }
                    }
                    if let Some(error) = &quote_error {
                        p { class: "bk-error", role: "alert", "{error_line(error)}" }
                    }
                    for (index, draft) in drafts_now.iter().enumerate() {
                        fieldset { class: "bk-fieldset", key: "{draft.stay_id}",
                            legend { "{booking.rooms.iter().find(|seen| seen.id == draft.stay_id).map(|seen| seen.room_name.as_str()).unwrap_or(draft.stay_id.as_str())}" }
                            if editor_now == Some(ChangeKind::Change) {
                                div { class: "bk-form",
                                    div {
                                        label { class: "bk-label", r#for: "bk-ca-{draft.stay_id}", "Check-in" }
                                        input {
                                            id: "bk-ca-{draft.stay_id}",
                                            class: "bk-input",
                                            r#type: "date",
                                            required: true,
                                            min: "{draft_bounds[index].0}",
                                            max: "{draft_bounds[index].1}",
                                            disabled: busy || pending_call.is_some(),
                                            value: "{draft.arrival}",
                                            oninput: move |event| {
                                                let mut next = drafts.read().clone();
                                                if let Some(seen) = next.get_mut(index) {
                                                    seen.arrival = event.value();
                                                }
                                                drafts.set(next);
                                                local_error.set(None);
                                            },
                                        }
                                    }
                                    div {
                                        label { class: "bk-label", r#for: "bk-cd-{draft.stay_id}", "Check-out" }
                                        input {
                                            id: "bk-cd-{draft.stay_id}",
                                            class: "bk-input",
                                            r#type: "date",
                                            required: true,
                                            min: "{draft_bounds[index].2}",
                                            max: "{draft_bounds[index].3}",
                                            disabled: busy || pending_call.is_some(),
                                            value: "{draft.departure}",
                                            oninput: move |event| {
                                                let mut next = drafts.read().clone();
                                                if let Some(seen) = next.get_mut(index) {
                                                    seen.departure = event.value();
                                                }
                                                drafts.set(next);
                                                local_error.set(None);
                                            },
                                        }
                                    }
                                    div {
                                        label { class: "bk-label", r#for: "bk-cr-{draft.stay_id}", "Room and rate" }
                                        select {
                                            id: "bk-cr-{draft.stay_id}",
                                            class: "bk-input",
                                            required: true,
                                            disabled: !booking.purchases.new_work || busy || pending_call.is_some(),
                                            onchange: {
                                                let rates = booking.editable_rates.clone();
                                                move |event| {
                                                    let chosen = event.value();
                                                    let mut next = drafts.read().clone();
                                                    if let Some(rate) = rates.iter().find(|seen| seen.id == chosen) {
                                                        if let Some(seen) = next.get_mut(index) {
                                                            seen.rate_id = rate.id.clone();
                                                            seen.type_id = rate.type_id.clone();
                                                        }
                                                    }
                                                    drafts.set(next);
                                                    local_error.set(None);
                                                }
                                            },
                                            if !booking.editable_rates.iter().any(|seen| seen.id == draft.rate_id) {
                                                option { value: "{draft.rate_id}", selected: true, "{booking.rooms.iter().find(|seen| seen.id == draft.stay_id).map(|seen| seen.room_name.as_str()).unwrap_or(draft.stay_id.as_str())} · Current rate" }
                                            }
                                            for rate in &booking.editable_rates {
                                                option { value: "{rate.id}", selected: draft.rate_id == rate.id, "{rate.room_name} · {rate.name}" }
                                            }
                                        }
                                    }
                                }
                                p { class: "bk-muted", "{booking.rooms.iter().find(|seen| seen.id == draft.stay_id).map(|seen| seen.adults).unwrap_or(0)} adult(s) · {booking.rooms.iter().find(|seen| seen.id == draft.stay_id).map(|seen| seen.child_ages.len()).unwrap_or(0)} child(ren)" }
                            } else {
                                p { class: "bk-muted", "This room will be cancelled according to its accepted cancellation terms." }
                            }
                        }
                    }
                    div { class: "bk-actions",
                        button {
                            class: "bk-btn bk-btn-ghost",
                            disabled: busy || pending_call.is_some(),
                            onclick: move |_| on_close_request.call(()),
                            "Close"
                        }
                        button {
                            class: "bk-btn",
                            disabled: quote_waiting || pending_call.is_some(),
                            onclick: move |_| on_review.call(()),
                            "Review price and terms"
                        }
                    }
                    if discard_armed_now && dirty_now {
                        div { class: "bk-notice", role: "alert",
                            p { class: "bk-h3", "Discard changes?" }
                            p { class: "bk-muted", "Your draft has unsaved changes." }
                            div { class: "bk-actions",
                                button {
                                    class: "bk-btn bk-btn-ghost",
                                    disabled: busy,
                                    onclick: move |_| on_keep_editing.call(()),
                                    "Keep editing"
                                }
                                button {
                                    class: "bk-btn",
                                    disabled: busy || pending_call.is_some(),
                                    onclick: move |_| on_close_editor.call(()),
                                    "Discard draft"
                                }
                            }
                        }
                    }
                }
            }
            if !booking.editable_rates.is_empty() {
                h3 { class: "bk-h3", "Editable rates" }
                div { class: "bk-rows",
                    for rate in &booking.editable_rates {
                        div { class: "bk-row-static",
                            div {
                                div { class: "bk-row-title", "{rate.name}" }
                                div { class: "bk-row-sub", "{rate.room_name}" }
                            }
                        }
                    }
                }
            }
            if !booking.refunds.is_empty() {
                h3 { class: "bk-h3", "Refunds" }
                div { class: "bk-rows",
                    for refund in &booking.refunds {
                        div { class: "bk-row-static",
                            div {
                                div { class: "bk-row-title", "{money(refund.amount_minor, &booking.currency)}" }
                                div { class: "bk-row-sub", "{join_bits(&[refund_label(&refund.state), refund.reason.as_str()])}" }
                            }
                        }
                    }
                }
            }
            h3 { class: "bk-h3", "Documents" }
            if booking.documents.is_empty() {
                p { class: "bk-muted", "No documents yet." }
            } else {
                div { class: "bk-rows",
                    for document in &booking.documents {
                        {document_row_view(document, open_doc)}
                    }
                }
            }
            if show_history(&booking) {
                details {
                    summary { class: "bk-h3", "Booking history" }
                    div { class: "bk-rows",
                        for entry in &booking.history {
                            {history_row_view(entry)}
                        }
                    }
                }
            }
            if !hotel_line(&booking).is_empty() || !booking.hotel_email.is_empty() {
                p { class: "bk-muted",
                    "{hotel_line(&booking)}"
                    if !booking.hotel_email.is_empty() {
                        " "
                        a { href: "mailto:{booking.hotel_email}", "{booking.hotel_email}" }
                    }
                }
            }
        }
    }
}

fn document_row_view(document: &DocumentRow, open_doc: Callback<String>) -> Element {
    let id = document.id.clone();
    rsx! {
        button {
            class: "bk-row",
            onclick: move |_| open_doc.call(id.clone()),
            div {
                div { class: "bk-row-title", "{document.kind}" }
                div { class: "bk-row-sub", "{doc_date(document.created_at)}" }
            }
        }
    }
}

fn document_view(document: &GuestDocument) -> Element {
    rsx! {
        div {
            h2 { class: "bk-h2", "{document.number} · {document.kind}" }
            dl { class: "bk-fields",
                div { class: "bk-field", dt { "Hotel" } dd { "{document.hotel}" } }
                div { class: "bk-field", dt { "Guest" } dd { "{document.guest}" } }
                if !document.guest_account.is_empty() {
                    div { class: "bk-field", dt { "Guest account" } dd { "{document.guest_account}" } }
                }
                div { class: "bk-field", dt { "Date" } dd { "{document.date}" } }
                div { class: "bk-field", dt { "Amount" } dd { "{money(document.amount, &document.currency)}" } }
                div { class: "bk-field", dt { "Due at issue" } dd { "{money(document.due_at_issue, &document.currency)}" } }
            }
            div { class: "bk-rows",
                for entry in &document.entries {
                    {entry_row_view(entry, &document.currency)}
                }
            }
            div { class: "bk-actions",
                a { class: "bk-btn", href: "{doc_href(document)}", download: "{doc_filename(document)}", "Download document" }
            }
        }
    }
}

fn history_row_view(row: &HistoryRow) -> Element {
    let view = history_row(row);
    rsx! {
        div { class: "bk-row-static",
            div {
                div { class: "bk-row-title", "{view.title}" }
                div { class: "bk-row-sub", "{view.sub}" }
            }
        }
    }
}

fn entry_row_view(entry: &DocumentEntry, currency: &str) -> Element {
    let row = entry_row(entry);
    rsx! {
        div { class: "bk-row-static",
            div {
                div { class: "bk-row-title", "{row.title}" }
                div { class: "bk-row-sub", "{row.sub}" }
                div { class: "bk-row-sub", "{entry_line(entry, currency)}" }
            }
            div { class: "bk-row-amount", "{row.amount}" }
        }
    }
}

#[component]
fn RecoverPanel(port: BookPort) -> Element {
    RecoverForm(port.0)
}

#[allow(non_snake_case)]
fn RecoverForm(port: Arc<dyn BookingPort>) -> Element {
    let mut number = use_signal(String::new);
    let mut email = use_signal(String::new);
    let mut local_error = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<(String, String)>);
    let mut live_ctx = use_signal(|| (port.clone(), booking_scope(&port, "", "")));
    let scope_now = booking_scope(&port, "", "");
    if !Arc::ptr_eq(&live_ctx.peek().0, &port) || live_ctx.peek().1 != scope_now {
        live_ctx.set((port.clone(), scope_now.clone()));
        if intent.peek().is_some() {
            intent.set(None);
        }
        if local_error.peek().is_some() {
            local_error.set(None);
        }
    }
    let recover_res = use_resource(move || {
        async move {
            let (p, scope) = live_ctx.read().clone();
            let want = intent.read().clone();
            match want {
                Some((want_number, want_email)) => {
                    (scope, Some(p.recover(&want_number, &want_email).await))
                }
                None => (scope, None),
            }
        }
    });
    let got = recover_res.read();
    let state = scoped_state((*got).as_ref(), &scope_now);
    let sent_message: Option<String> = match state {
        Some(Ok(message)) => Some(message.clone()),
        _ => None,
    };
    let send_error: Option<BookingError> = match state {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let sending = intent.read().is_some() && recover_res.pending();
    let on_send = Callback::new(move |_: ()| {
        let waiting_now = intent.read().is_some() && recover_res.pending();
        if !submit_ok(waiting_now) {
            return;
        }
        match recover_of(&number.read(), &email.read()) {
            Ok(pair) => {
                local_error.set(None);
                intent.set(Some(pair));
                let mut r = recover_res;
                r.restart();
            }
            Err(error) => local_error.set(Some(error_line(&error))),
        }
    });
    let number_now = number.read().clone();
    let email_now = email.read().clone();
    let error_now = local_error.read().clone();
    rsx! {
        div {
            h3 { class: "bk-h3", "Find your booking" }
            p { class: "bk-muted", "Enter the confirmation number and booking email. If they match a booking, a private access link will be emailed to you." }
            div { class: "bk-form",
                div {
                    label { class: "bk-label", r#for: "bk-rc-number", "Confirmation number" }
                    input {
                        id: "bk-rc-number",
                        class: "bk-input",
                        r#type: "text",
                        required: true,
                        autocomplete: "off",
                        disabled: sending,
                        value: "{number_now}",
                        oninput: move |event| {
                            number.set(event.value());
                            local_error.set(None);
                            intent.set(None);
                            let mut r = recover_res;
                            r.restart();
                        },
                    }
                }
                div {
                    label { class: "bk-label", r#for: "bk-rc-email", "Booking email" }
                    input {
                        id: "bk-rc-email",
                        class: "bk-input",
                        r#type: "email",
                        required: true,
                        autocomplete: "email",
                        disabled: sending,
                        value: "{email_now}",
                        oninput: move |event| {
                            email.set(event.value());
                            local_error.set(None);
                            intent.set(None);
                            let mut r = recover_res;
                            r.restart();
                        },
                    }
                }
            }
            if let Some(message) = &error_now {
                p { class: "bk-error", role: "alert", "{message}" }
            }
            if let Some(error) = &send_error {
                div {
                    p { class: "bk-error", role: "alert", "{recover_line(error)}" }
                    if retryable(error) {
                        button {
                            class: "bk-btn bk-btn-ghost",
                            disabled: sending,
                            onclick: move |_| on_send.call(()),
                            "Try again"
                        }
                    }
                }
            }
            if let Some(message) = &sent_message {
                p { class: "bk-notice", role: "status", "{message}" }
            }
            div { class: "bk-actions",
                button {
                    class: "bk-btn",
                    disabled: sending,
                    onclick: move |_| on_send.call(()),
                    if sending {
                        "Sending…"
                    } else {
                        "Email a private link"
                    }
                }
            }
        }
    }
}

#[component]
fn SelPanel(
    port: BookPort,
    slug: String,
    property_id: String,
    cart: Signal<Vec<Sel>>,
    cart_hotel: Signal<Option<String>>,
    pend: Signal<bool>,
) -> Element {
    SelForm(port.0, slug, property_id, cart, cart_hotel, pend)
}

#[allow(non_snake_case)]
fn SelForm(
    port: Arc<dyn BookingPort>,
    slug: String,
    property_id: String,
    mut cart: Signal<Vec<Sel>>,
    mut cart_hotel: Signal<Option<String>>,
    mut pend: Signal<bool>,
) -> Element {
    let mut guest_name = use_signal(String::new);
    let mut guest_email = use_signal(String::new);
    let mut guest_phone = use_signal(String::new);
    let mut notes = use_signal(String::new);
    let mut agreed = use_signal(|| false);
    let mut local_error = use_signal(|| None::<String>);
    let mut quote_intent = use_signal(|| None::<Vec<RoomChoice>>);
    let mut live_ctx = use_signal(|| (port.clone(), booking_scope(&port, &slug, &property_id)));
    let scope_now = booking_scope(&port, &slug, &property_id);
    if !Arc::ptr_eq(&live_ctx.peek().0, &port) || live_ctx.peek().1 != scope_now {
        live_ctx.set((port.clone(), scope_now.clone()));
    }
    let quote_hotel = cart_hotel;
    let quote_res = use_resource(move || {
        let quote_hotel = quote_hotel;
        async move {
            let (p, scope) = live_ctx.read().clone();
            let want = quote_intent.read().clone();
            match want {
                Some(rooms) => {
                    let property = quote_hotel.read().clone().unwrap_or_default();
                    (scope, Some(p.quote(&property, &rooms).await))
                }
                None => (scope, None),
            }
        }
    });
    let mut reserve_intent = use_signal(|| None::<ReserveCall>);
    let mut reserve_pending = use_signal(|| None::<ReserveCall>);
    let reserve_res = use_resource(move || {
        async move {
            let (p, scope) = live_ctx.read().clone();
            let want = reserve_intent.read().clone();
            match want {
                Some(call) => (scope, Some(p.reserve(&call.input, &call.key).await)),
                None => (scope, None),
            }
        }
    });
    let reserve_scope = scope_now.clone();
    use_effect(move || {
        let got = reserve_res.read();
        let done = matches!(scoped_state((*got).as_ref(), &reserve_scope), Some(Ok(_)));
        pend.set(reserve_pending.read().is_some() && !done);
    });
    let quote_got = quote_res.read();
    let quote_state = scoped_state((*quote_got).as_ref(), &scope_now);
    let reserve_got = reserve_res.read();
    let reserve_state = scoped_state((*reserve_got).as_ref(), &scope_now);
    let quote_rooms = quote_intent.read().clone();
    let quoted: Option<QuoteGrant> = match quote_state {
        Some(Ok(grant)) => Some(grant.clone()),
        _ => None,
    }
    .filter(|grant| {
        grant.quote.property_id == property_id
            && quote_rooms
                .as_ref()
                .is_some_and(|rooms| grant_pins(grant, rooms) && quote_fits(rooms, &cart.read()))
    });
    let receipt: Option<Receipt> = match reserve_state {
        Some(Ok(done)) => booked_for(done, &property_id).cloned(),
        _ => None,
    };
    let quote_error: Option<BookingError> = match quote_state {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let reserve_error: Option<BookingError> = match reserve_state {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let quote_failed = quote_error.is_some();
    let pending = reserve_pending.read().clone();
    let quote_waiting = quote_intent.read().is_some() && quote_res.pending();
    let reserve_waiting = reserve_intent.read().is_some() && reserve_res.pending();
    let busy = quote_waiting || reserve_waiting;
    let locked = pending.is_some() || busy || *pend.read();
    let on_review = Callback::new(move |_: ()| {
        if reserve_pending.read().is_some() || *pend.read() {
            local_error.set(Some(
                "Recover the original reservation before requesting a fresh quote.".to_owned(),
            ));
            return;
        }
        let rooms = sel_rooms(&cart.read());
        if rooms.is_empty() {
            local_error.set(Some("Add at least one room to your selection.".to_owned()));
            return;
        }
        local_error.set(None);
        agreed.set(false);
        quote_intent.set(Some(rooms));
        let mut r = quote_res;
        r.restart();
    });
    let quoted_for_reserve = quoted.clone();
    let property_for_reserve = property_id.clone();
    let on_reserve = Callback::new(move |_: ()| {
        let waiting_now = reserve_intent.read().is_some() && reserve_res.pending();
        if !submit_ok(waiting_now) {
            return;
        }
        if !*agreed.read() {
            local_error.set(Some(
                "Review the dates, full price and cancellation terms first.".to_owned(),
            ));
            return;
        }
        if reserve_pending.read().is_none() && *pend.read() {
            local_error.set(Some(
                "Recover the original reservation first. Your newer details are retained."
                    .to_owned(),
            ));
            return;
        }
        let Some(grant) = quoted_for_reserve.clone() else {
            local_error.set(Some("Review the original price first.".to_owned()));
            return;
        };
        let (guest, guest_notes) = match guest_of(
            &guest_name.read(),
            &guest_email.read(),
            &guest_phone.read(),
            &notes.read(),
        ) {
            Ok(pair) => pair,
            Err(error) => {
                local_error.set(Some(error_line(&error)));
                return;
            }
        };
        let want = ReserveIn {
            property_id: property_for_reserve.clone(),
            guest,
            notes: guest_notes,
            quote_token: grant.token.clone(),
        };
        let call = match reserve_pending.read().clone() {
            Some(mut existing) => {
                if existing.input != want {
                    local_error.set(Some(
                        "Recover the original reservation first. Your newer details are retained."
                            .to_owned(),
                    ));
                    return;
                }
                existing.replayed = true;
                existing
            }
            None => match new_intent_nonce().and_then(|nonce| uuid_key(&nonce)) {
                Some(key) => ReserveCall {
                    input: want,
                    key,
                    replayed: false,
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
        reserve_pending.set(Some(call.clone()));
        pend.set(true);
        reserve_intent.set(Some(call));
        let mut r = reserve_res;
        r.restart();
    });
    let on_recover = Callback::new(move |_: ()| {
        let waiting_now = reserve_intent.read().is_some() && reserve_res.pending();
        if !submit_ok(waiting_now) {
            return;
        }
        let Some(mut call) = reserve_pending.read().clone() else {
            return;
        };
        call.replayed = true;
        local_error.set(None);
        reserve_pending.set(Some(call.clone()));
        pend.set(true);
        reserve_intent.set(Some(call));
        let mut r = reserve_res;
        r.restart();
    });
    let on_discard = Callback::new(move |_: ()| {
        reserve_pending.set(None);
        reserve_intent.set(None);
        local_error.set(None);
        let mut r = reserve_res;
        r.restart();
    });
    let on_back = Callback::new(move |_: ()| {
        quote_intent.set(None);
        agreed.set(false);
        let mut r = quote_res;
        r.restart();
    });
    let on_refresh_quote = Callback::new(move |_: ()| {
        reserve_pending.set(None);
        reserve_intent.set(None);
        quote_intent.set(None);
        agreed.set(false);
        local_error.set(None);
        let mut a = reserve_res;
        a.restart();
        let mut b = quote_res;
        b.restart();
    });
    let on_new = Callback::new(move |_: ()| {
        reserve_pending.set(None);
        reserve_intent.set(None);
        quote_intent.set(None);
        agreed.set(false);
        local_error.set(None);
        cart.set(Vec::new());
        cart_hotel.set(None);
        let mut a = reserve_res;
        a.restart();
        let mut b = quote_res;
        b.restart();
    });
    let cart_now = cart.read().clone();
    let name_now = guest_name.read().clone();
    let email_now = guest_email.read().clone();
    let phone_now = guest_phone.read().clone();
    let notes_now = notes.read().clone();
    let agreed_now = *agreed.read();
    let error_now = local_error.read().clone();
    if cart_now.is_empty() && receipt.is_none() && pending.is_none() {
        return rsx! {};
    }
    rsx! {
        div {
            h3 { class: "bk-h3", "Your selection" }
            if let Some(receipt_now) = &receipt {
                {receipt_view(receipt_now, &slug, quoted.as_ref().map(|grant| &grant.quote))}
                div { class: "bk-actions",
                    button {
                        class: "bk-btn bk-btn-ghost",
                        onclick: move |_| on_new.call(()),
                        "Book another stay"
                    }
                }
            } else {
                div { class: "bk-rows",
                    for (index, item) in cart_now.iter().enumerate() {
                        div { class: "bk-row-static", key: "{item.room.rate_id}-{index}",
                            div {
                                div { class: "bk-row-title", "{item.label}" }
                                div { class: "bk-row-sub", "{item.room.arrival} to {item.room.departure} · {item.room.quantity} room(s)" }
                            }
                            button {
                                class: "bk-btn bk-btn-ghost",
                                disabled: locked,
                                onclick: {
                                    move |_| {
                                        if !drop_ok(
                                            reserve_pending.read().is_some(),
                                            quote_intent.read().is_some(),
                                            quote_failed,
                                        ) {
                                            return;
                                        }
                                        let next = drop_sel(&cart.read(), index);
                                        if next.is_empty() {
                                            cart_hotel.set(None);
                                        }
                                        cart.set(next);
                                        agreed.set(false);
                                        quote_intent.set(None);
                                        local_error.set(None);
                                        let mut r = quote_res;
                                        r.restart();
                                    }
                                },
                                "Remove"
                            }
                        }
                    }
                }
                if pending.is_some() {
                    div { class: "bk-notice", role: "alert",
                        if reserve_error.as_ref().is_some_and(|error| quote_refresh(error, pending.as_ref().is_some_and(|call| call.replayed))) {
                            p { "The price changed since this quote. Refresh the quote and review the new price before continuing." }
                            button {
                                class: "bk-btn bk-btn-ghost",
                                onclick: move |_| on_refresh_quote.call(()),
                                "Refresh quote"
                            }
                        } else if reserve_error.as_ref().is_some_and(|error| reserve_discard(error, pending.as_ref().is_some_and(|call| call.replayed))) {
                            p { "Your original reservation was rejected. Discard it to review a new price." }
                            button {
                                class: "bk-btn bk-btn-ghost",
                                onclick: move |_| on_discard.call(()),
                                "Discard and start over"
                            }
                        } else {
                            p { "The result of your original reservation is uncertain. Recover it before starting another request. Your newer details are retained." }
                            button {
                                class: "bk-btn bk-btn-ghost",
                                disabled: reserve_waiting,
                                onclick: move |_| on_recover.call(()),
                                "Recover original reservation"
                            }
                        }
                    }
                }
                if let Some(message) = &error_now {
                    p { class: "bk-error", role: "alert", "{message}" }
                }
                if let Some(error) = &reserve_error {
                    div {
                        p { class: "bk-error", role: "alert", "{error_line(error)}" }
                        if reserve_discard(error, pending.as_ref().is_some_and(|call| call.replayed)) {
                            button {
                                class: "bk-btn bk-btn-ghost",
                                onclick: move |_| on_discard.call(()),
                                "Discard and start over"
                            }
                        }
                        if quote_refresh(error, pending.as_ref().is_some_and(|call| call.replayed)) {
                            button {
                                class: "bk-btn bk-btn-ghost",
                                onclick: move |_| on_refresh_quote.call(()),
                                "Refresh quote"
                            }
                        }
                    }
                }
                if quote_waiting {
                    p { class: "bk-muted", role: "status", "Loading…" }
                }
                if let Some(error) = &quote_error {
                    p { class: "bk-error", role: "alert", "{error_line(error)}" }
                }
                if let Some(grant) = &quoted {
                    {quote_view(&grant.quote)}
                    div { class: "bk-form",
                        div {
                            label { class: "bk-label", r#for: "bk-sel-gn", "Full name" }
                            input {
                                id: "bk-sel-gn",
                                class: "bk-input",
                                r#type: "text",
                                required: true,
                                autocomplete: "name",
                                disabled: locked,
                                value: "{name_now}",
                                oninput: move |event| {
                                    guest_name.set(event.value());
                                    local_error.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "bk-label", r#for: "bk-sel-ge", "Email" }
                            input {
                                id: "bk-sel-ge",
                                class: "bk-input",
                                r#type: "email",
                                required: true,
                                autocomplete: "email",
                                disabled: locked,
                                value: "{email_now}",
                                oninput: move |event| {
                                    guest_email.set(event.value());
                                    local_error.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "bk-label", r#for: "bk-sel-gp", "Phone" }
                            input {
                                id: "bk-sel-gp",
                                class: "bk-input",
                                r#type: "tel",
                                required: true,
                                autocomplete: "tel",
                                disabled: locked,
                                value: "{phone_now}",
                                oninput: move |event| {
                                    guest_phone.set(event.value());
                                    local_error.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "bk-label", r#for: "bk-sel-no", "Special requests" }
                            textarea {
                                id: "bk-sel-no",
                                class: "bk-input",
                                rows: "3",
                                disabled: locked,
                                value: "{notes_now}",
                                oninput: move |event| {
                                    notes.set(event.value());
                                    local_error.set(None);
                                },
                            }
                        }
                    }
                    div { class: "bk-check",
                        input {
                            id: "bk-sel-ok",
                            r#type: "checkbox",
                            required: true,
                            checked: agreed_now,
                            disabled: locked,
                            onchange: move |_| {
                                let current = *agreed.read();
                                agreed.set(!current);
                            },
                        }
                        label { r#for: "bk-sel-ok", "I have reviewed the dates, full price and cancellation terms." }
                    }
                    div { class: "bk-actions",
                        button {
                            class: "bk-btn bk-btn-ghost",
                            disabled: pending.is_some() || reserve_waiting,
                            onclick: move |_| on_back.call(()),
                            "Back / refresh quote"
                        }
                        button {
                            class: "bk-btn",
                            disabled: reserve_waiting || pending.is_some(),
                            onclick: move |_| on_reserve.call(()),
                            if reserve_waiting {
                                "Preparing booking…"
                            } else if grant.quote.due_now > 0 {
                                "Continue to secure payment"
                            } else {
                                "Confirm reservation"
                            }
                        }
                    }
                } else if !quote_waiting {
                    div { class: "bk-actions",
                        button {
                            class: "bk-btn",
                            disabled: locked,
                            onclick: move |_| on_review.call(()),
                            "Review selection price and policy"
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct ReserveCall {
    input: ReserveIn,
    key: String,
    replayed: bool,
}

#[component]
fn OfferPanel(
    port: BookPort,
    slug: String,
    property_id: String,
    offer: Quote,
    content: Option<RoomContent>,
    cart: Signal<Vec<Sel>>,
    cart_hotel: Signal<Option<String>>,
    pend: Signal<bool>,
) -> Element {
    OfferForm(port.0, slug, property_id, offer, content, cart, cart_hotel, pend)
}

#[allow(non_snake_case)]
fn OfferForm(
    port: Arc<dyn BookingPort>,
    slug: String,
    property_id: String,
    offer: Quote,
    content: Option<RoomContent>,
    mut cart: Signal<Vec<Sel>>,
    mut cart_hotel: Signal<Option<String>>,
    mut pend: Signal<bool>,
) -> Element {
    let line = offer.lines.first().cloned();
    let mut arrival = use_signal(|| line.as_ref().map(|seen| seen.arrival.clone()).unwrap_or_default());
    let mut departure = use_signal(|| line.as_ref().map(|seen| seen.departure.clone()).unwrap_or_default());
    let mut adults = use_signal(|| line.as_ref().map(|seen| seen.adults.to_string()).unwrap_or_default());
    let mut children = use_signal(|| {
        line.as_ref()
            .map(|seen| seen.child_ages.iter().map(|age| age.to_string()).collect::<Vec<_>>().join(", "))
            .unwrap_or_default()
    });
    let mut quantity = use_signal(|| line.as_ref().map(|seen| seen.quantity.to_string()).unwrap_or_default());
    let mut guest_name = use_signal(String::new);
    let mut guest_email = use_signal(String::new);
    let mut guest_phone = use_signal(String::new);
    let mut notes = use_signal(String::new);
    let mut agreed = use_signal(|| false);
    let mut local_error = use_signal(|| None::<String>);
    let mut quote_intent = use_signal(|| None::<RoomChoice>);
    let mut live_ctx = use_signal(|| (port.clone(), booking_scope(&port, &slug, &property_id)));
    let scope_now = booking_scope(&port, &slug, &property_id);
    if !Arc::ptr_eq(&live_ctx.peek().0, &port) || live_ctx.peek().1 != scope_now {
        live_ctx.set((port.clone(), scope_now.clone()));
    }
    let quote_property = property_id.clone();
    let quote_res = use_resource(move || {
        let quote_property = quote_property.clone();
        async move {
            let (p, scope) = live_ctx.read().clone();
            let want = quote_intent.read().clone();
            match want {
                Some(room) => (scope, Some(p.quote(&quote_property, &[room]).await)),
                None => (scope, None),
            }
        }
    });
    let mut reserve_intent = use_signal(|| None::<ReserveCall>);
    let mut reserve_pending = use_signal(|| None::<ReserveCall>);
    let reserve_res = use_resource(move || {
        async move {
            let (p, scope) = live_ctx.read().clone();
            let want = reserve_intent.read().clone();
            match want {
                Some(call) => (scope, Some(p.reserve(&call.input, &call.key).await)),
                None => (scope, None),
            }
        }
    });
    let reserve_scope = scope_now.clone();
    use_effect(move || {
        let got = reserve_res.read();
        let done = matches!(scoped_state((*got).as_ref(), &reserve_scope), Some(Ok(_)));
        if reserve_pending.read().is_some() && !done {
            pend.set(true);
        } else if done {
            pend.set(false);
        }
    });
    let quote_got = quote_res.read();
    let quote_state = scoped_state((*quote_got).as_ref(), &scope_now);
    let reserve_got = reserve_res.read();
    let reserve_state = scoped_state((*reserve_got).as_ref(), &scope_now);
    let wanted_room = quote_intent.read().clone();
    let quoted: Option<QuoteGrant> = match quote_state {
        Some(Ok(grant)) => wanted_room
            .as_ref()
            .and_then(|room| grant_for(grant, &property_id, room))
            .cloned(),
        _ => None,
    };
    let receipt: Option<Receipt> = match reserve_state {
        Some(Ok(done)) => booked_for(done, &property_id).cloned(),
        _ => None,
    };
    let quote_error: Option<BookingError> = match quote_state {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let reserve_error: Option<BookingError> = match reserve_state {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let pending = reserve_pending.read().clone();
    let quote_waiting = quote_intent.read().is_some() && quote_res.pending();
    let reserve_waiting = reserve_intent.read().is_some() && reserve_res.pending();
    let busy = quote_waiting || reserve_waiting;
    let pend_now = *pend.read();
    let locked = pending.is_some() || busy || pend_now;
    let line_for_review = line.clone();
    let on_review = Callback::new(move |_: ()| {
        if reserve_pending.read().is_some() || *pend.read() {
            local_error.set(Some("Recover the original reservation before requesting a fresh quote.".to_owned()));
            return;
        }
        let Some(line_now) = line_for_review.clone() else {
            local_error.set(Some("That room is no longer available. Search again.".to_owned()));
            return;
        };
        match room_of(&line_now, &arrival.read(), &departure.read(), &adults.read(), &children.read(), &quantity.read()) {
            Ok(room) => {
                local_error.set(None);
                agreed.set(false);
                quote_intent.set(Some(room));
                let mut r = quote_res;
                r.restart();
            }
            Err(error) => local_error.set(Some(error_line(&error))),
        }
    });
    let quoted_for_reserve = quoted.clone();
    let property_for_reserve = property_id.clone();
    let on_reserve = Callback::new(move |_: ()| {
        let waiting_now = reserve_intent.read().is_some() && reserve_res.pending();
        if !submit_ok(waiting_now) {
            return;
        }
        if !*agreed.read() {
            local_error.set(Some("Review the dates, full price and cancellation terms first.".to_owned()));
            return;
        }
        if reserve_pending.read().is_none() && *pend.read() {
            local_error.set(Some("Recover the original reservation first. Your newer details are retained.".to_owned()));
            return;
        }
        let Some(grant) = quoted_for_reserve.clone() else {
            local_error.set(Some("Review the original price first.".to_owned()));
            return;
        };
        let (guest, guest_notes) = match guest_of(&guest_name.read(), &guest_email.read(), &guest_phone.read(), &notes.read()) {
            Ok(pair) => pair,
            Err(error) => {
                local_error.set(Some(error_line(&error)));
                return;
            }
        };
        let want = ReserveIn {
            property_id: property_for_reserve.clone(),
            guest,
            notes: guest_notes,
            quote_token: grant.token.clone(),
        };
        let call = match reserve_pending.read().clone() {
            Some(mut existing) => {
                if existing.input != want {
                    local_error.set(Some("Recover the original reservation first. Your newer details are retained.".to_owned()));
                    return;
                }
                existing.replayed = true;
                existing
            }
            None => match new_intent_nonce().and_then(|nonce| uuid_key(&nonce)) {
                Some(key) => ReserveCall { input: want, key, replayed: false },
                None => {
                    local_error.set(Some("Secure request key is unavailable. Reload the page, then try again.".to_owned()));
                    return;
                }
            },
        };
        local_error.set(None);
        reserve_pending.set(Some(call.clone()));
        pend.set(true);
        reserve_intent.set(Some(call));
        let mut r = reserve_res;
        r.restart();
    });
    let on_recover = Callback::new(move |_: ()| {
        let waiting_now = reserve_intent.read().is_some() && reserve_res.pending();
        if !submit_ok(waiting_now) {
            return;
        }
        let Some(mut call) = reserve_pending.read().clone() else {
            return;
        };
        call.replayed = true;
        local_error.set(None);
        reserve_pending.set(Some(call.clone()));
        pend.set(true);
        reserve_intent.set(Some(call));
        let mut r = reserve_res;
        r.restart();
    });
    let on_discard = Callback::new(move |_: ()| {
        reserve_pending.set(None);
        reserve_intent.set(None);
        pend.set(false);
        local_error.set(None);
        let mut r = reserve_res;
        r.restart();
    });
    let on_back = Callback::new(move |_: ()| {
        quote_intent.set(None);
        agreed.set(false);
        let mut r = quote_res;
        r.restart();
    });
    let on_refresh_quote = Callback::new(move |_: ()| {
        reserve_pending.set(None);
        reserve_intent.set(None);
        pend.set(false);
        quote_intent.set(None);
        agreed.set(false);
        local_error.set(None);
        let mut a = reserve_res;
        a.restart();
        let mut b = quote_res;
        b.restart();
    });
    let on_new = Callback::new(move |_: ()| {
        reserve_pending.set(None);
        reserve_intent.set(None);
        pend.set(false);
        quote_intent.set(None);
        agreed.set(false);
        local_error.set(None);
        let mut a = reserve_res;
        a.restart();
        let mut b = quote_res;
        b.restart();
    });
    let line_for_add = line.clone();
    let add_property = property_id.clone();
    let on_add_sel = Callback::new(move |_: ()| {
        if reserve_pending.read().is_some() || *pend.read() {
            local_error.set(Some(
                "Recover the original reservation before adding more rooms.".to_owned(),
            ));
            return;
        }
        let Some(line_now) = line_for_add.clone() else {
            local_error.set(Some("That room is no longer available. Search again.".to_owned()));
            return;
        };
        match room_of(
            &line_now,
            &arrival.read(),
            &departure.read(),
            &adults.read(),
            &children.read(),
            &quantity.read(),
        ) {
            Ok(room) => {
                let item = Sel {
                    room,
                    label: sel_label(&line_now),
                };
                let current = cart.read().clone();
                if let Err(error) =
                    cart_hotel_ok(&current, cart_hotel.read().as_deref(), &add_property)
                {
                    local_error.set(Some(error_line(&error)));
                    return;
                }
                match add_sel(&current, item) {
                    Ok(next) => {
                        cart.set(next);
                        cart_hotel.set(Some(add_property.clone()));
                        local_error.set(None);
                    }
                    Err(error) => local_error.set(Some(error_line(&error))),
                }
            }
            Err(error) => local_error.set(Some(error_line(&error))),
        }
    });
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
    let error_now = local_error.read().clone();
    let rate_key = line.as_ref().map(|seen| seen.rate_id.clone()).unwrap_or_default();
    rsx! {
        div {
            {offer_row_view(&offer)}
            if let Some(room_content) = &content {
                Gallery { slug: slug.clone(), images: room_content.images.clone(), compact: true, interactive: true }
                if !room_content.description.is_empty() {
                    p { class: "bk-muted", "{room_content.description}" }
                }
                if !content_line(room_content).is_empty() {
                    p { class: "bk-muted", "{content_line(room_content)}" }
                }
            }
            if let Some(receipt_now) = &receipt {
                {receipt_view(receipt_now, &slug, quoted.as_ref().map(|grant| &grant.quote))}
                div { class: "bk-actions",
                    button {
                        class: "bk-btn bk-btn-ghost",
                        onclick: move |_| on_new.call(()),
                        "Book another stay"
                    }
                }
            } else {
                if pending.is_some() {
                    div { class: "bk-notice", role: "alert",
                        if reserve_error.as_ref().is_some_and(|error| quote_refresh(error, pending.as_ref().is_some_and(|call| call.replayed))) {
                            p { "The price changed since this quote. Refresh the quote and review the new price before continuing." }
                            button {
                                class: "bk-btn bk-btn-ghost",
                                onclick: move |_| on_refresh_quote.call(()),
                                "Refresh quote"
                            }
                        } else if reserve_error.as_ref().is_some_and(|error| reserve_discard(error, pending.as_ref().is_some_and(|call| call.replayed))) {
                            p { "Your original reservation was rejected. Discard it to review a new price." }
                            button {
                                class: "bk-btn bk-btn-ghost",
                                onclick: move |_| on_discard.call(()),
                                "Discard and start over"
                            }
                        } else {
                            p { "The result of your original reservation is uncertain. Recover it before starting another request. Your newer details are retained." }
                            button {
                                class: "bk-btn bk-btn-ghost",
                                disabled: reserve_waiting,
                                onclick: move |_| on_recover.call(()),
                                "Recover original reservation"
                            }
                        }
                    }
                }
                if let Some(message) = &error_now {
                    p { class: "bk-error", role: "alert", "{message}" }
                }
                if let Some(error) = &reserve_error {
                    div {
                        p { class: "bk-error", role: "alert", "{error_line(error)}" }
                        if reserve_discard(error, pending.as_ref().is_some_and(|call| call.replayed)) {
                            button {
                                class: "bk-btn bk-btn-ghost",
                                onclick: move |_| on_discard.call(()),
                                "Discard and start over"
                            }
                        }
                        if quote_refresh(error, pending.as_ref().is_some_and(|call| call.replayed)) {
                            button {
                                class: "bk-btn bk-btn-ghost",
                                onclick: move |_| on_refresh_quote.call(()),
                                "Refresh quote"
                            }
                        }
                    }
                }
                div { class: "bk-form",
                    div {
                        label { class: "bk-label", r#for: "bk-ar-{rate_key}", "Check-in" }
                        input {
                            id: "bk-ar-{rate_key}",
                            class: "bk-input",
                            r#type: "date",
                            required: true,
                            disabled: locked,
                            value: "{arrival_now}",
                            oninput: move |event| {
                                arrival.set(event.value());
                                local_error.set(None);
                                agreed.set(false);
                                quote_intent.set(None);
                                let mut r = quote_res;
                                r.restart();
                            },
                        }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-de-{rate_key}", "Check-out" }
                        input {
                            id: "bk-de-{rate_key}",
                            class: "bk-input",
                            r#type: "date",
                            required: true,
                            disabled: locked,
                            value: "{departure_now}",
                            oninput: move |event| {
                                departure.set(event.value());
                                local_error.set(None);
                                agreed.set(false);
                                quote_intent.set(None);
                                let mut r = quote_res;
                                r.restart();
                            },
                        }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-ad-{rate_key}", "Adults per room" }
                        input {
                            id: "bk-ad-{rate_key}",
                            class: "bk-input",
                            r#type: "number",
                            min: "1",
                            max: "50",
                            required: true,
                            disabled: locked,
                            value: "{adults_now}",
                            oninput: move |event| {
                                adults.set(event.value());
                                local_error.set(None);
                                agreed.set(false);
                                quote_intent.set(None);
                                let mut r = quote_res;
                                r.restart();
                            },
                        }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-ch-{rate_key}", "Child ages per room" }
                        input {
                            id: "bk-ch-{rate_key}",
                            class: "bk-input",
                            placeholder: "e.g. 4, 9",
                            disabled: locked,
                            value: "{children_now}",
                            oninput: move |event| {
                                children.set(event.value());
                                local_error.set(None);
                                agreed.set(false);
                                quote_intent.set(None);
                                let mut r = quote_res;
                                r.restart();
                            },
                        }
                        p { class: "bk-muted", "Leave child ages blank for adults only. Every guest counts toward room capacity." }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-qu-{rate_key}", "Rooms per selection" }
                        input {
                            id: "bk-qu-{rate_key}",
                            class: "bk-input",
                            r#type: "number",
                            min: "1",
                            max: "20",
                            required: true,
                            disabled: locked,
                            value: "{quantity_now}",
                            oninput: move |event| {
                                quantity.set(event.value());
                                local_error.set(None);
                                agreed.set(false);
                                quote_intent.set(None);
                                let mut r = quote_res;
                                r.restart();
                            },
                        }
                    }
                }
                if quote_waiting {
                    p { class: "bk-muted", role: "status", "Loading…" }
                }
                if let Some(error) = &quote_error {
                    p { class: "bk-error", role: "alert", "{error_line(error)}" }
                }
                if let Some(grant) = &quoted {
                    {quote_view(&grant.quote)}
                    div { class: "bk-form",
                        div {
                            label { class: "bk-label", r#for: "bk-gn-{rate_key}", "Full name" }
                            input {
                                id: "bk-gn-{rate_key}",
                                class: "bk-input",
                                r#type: "text",
                                required: true,
                                autocomplete: "name",
                                disabled: locked,
                                value: "{name_now}",
                                oninput: move |event| {
                                    guest_name.set(event.value());
                                    local_error.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "bk-label", r#for: "bk-ge-{rate_key}", "Email" }
                            input {
                                id: "bk-ge-{rate_key}",
                                class: "bk-input",
                                r#type: "email",
                                required: true,
                                autocomplete: "email",
                                disabled: locked,
                                value: "{email_now}",
                                oninput: move |event| {
                                    guest_email.set(event.value());
                                    local_error.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "bk-label", r#for: "bk-gp-{rate_key}", "Phone" }
                            input {
                                id: "bk-gp-{rate_key}",
                                class: "bk-input",
                                r#type: "tel",
                                required: true,
                                autocomplete: "tel",
                                disabled: locked,
                                value: "{phone_now}",
                                oninput: move |event| {
                                    guest_phone.set(event.value());
                                    local_error.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "bk-label", r#for: "bk-no-{rate_key}", "Special requests" }
                            textarea {
                                id: "bk-no-{rate_key}",
                                class: "bk-input",
                                rows: "3",
                                disabled: locked,
                                value: "{notes_now}",
                                oninput: move |event| {
                                    notes.set(event.value());
                                    local_error.set(None);
                                },
                            }
                        }
                    }
                    div { class: "bk-check",
                        input {
                            id: "bk-ok-{rate_key}",
                            r#type: "checkbox",
                            required: true,
                            checked: agreed_now,
                            disabled: locked,
                            onchange: move |_| {
                                let current = *agreed.read();
                                agreed.set(!current);
                            },
                        }
                        label { r#for: "bk-ok-{rate_key}", "I have reviewed the dates, full price and cancellation terms." }
                    }
                    div { class: "bk-actions",
                        button {
                            class: "bk-btn bk-btn-ghost",
                            disabled: pending.is_some() || reserve_waiting || pend_now,
                            onclick: move |_| on_back.call(()),
                            "Back / refresh quote"
                        }
                        button {
                            class: "bk-btn",
                            disabled: reserve_waiting || pending.is_some() || pend_now,
                            onclick: move |_| on_reserve.call(()),
                            if reserve_waiting {
                                "Preparing booking…"
                            } else if grant.quote.due_now > 0 {
                                "Continue to secure payment"
                            } else {
                                "Confirm reservation"
                            }
                        }
                    }
                } else if !quote_waiting {
                    div { class: "bk-actions",
                        button {
                            class: "bk-btn bk-btn-ghost",
                            disabled: busy || pending.is_some() || pend_now,
                            onclick: move |_| on_add_sel.call(()),
                            "Add room to selection"
                        }
                        button {
                            class: "bk-btn",
                            disabled: busy || pending.is_some() || pend_now,
                            onclick: move |_| on_review.call(()),
                            "Review price and policy"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HotelRecord(
    port: Arc<dyn BookingPort>,
    holding_slug: String,
    property_id: String,
    search: SearchInput,
) -> Element {
    let language = use_signal(|| "en".to_owned());
    let theme = use_signal(|| "system".to_owned());
    let mut payment_attempt = use_signal(|| AttemptParam::Missing);
    use_future(move || async move {
        #[cfg(target_arch = "wasm32")]
        {
            let search = document::eval("return location.search;")
                .join::<String>()
                .await
                .unwrap_or_default();
            payment_attempt.set(attempt_param(&search));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = &mut payment_attempt;
        }
    });
    let start = search_start(&search, now_ms());
    let mut applied = use_signal(|| start.clone());
    let mut arrival = use_signal(|| start.arrival.clone());
    let mut departure = use_signal(|| start.departure.clone());
    let mut adults = use_signal(|| start.adults.to_string());
    let mut children = use_signal(|| {
        start
            .child_ages
            .iter()
            .map(|age| age.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    });
    let mut quantity = use_signal(|| start.quantity.to_string());
    search_defaults_fill(
        search.clone(),
        start,
        applied,
        arrival,
        departure,
        adults,
        children,
        quantity,
    );
    let mut search_error = use_signal(|| None::<String>);
    let mut cart = use_signal(Vec::<Sel>::new);
    let mut cart_hotel = use_signal(|| None::<String>);
    let mut pend = use_signal(|| false);
    let mut live_ctx =
        use_signal(|| (port.clone(), booking_scope(&port, &holding_slug, &property_id)));
    let scope_now = booking_scope(&port, &holding_slug, &property_id);
    if !Arc::ptr_eq(&live_ctx.peek().0, &port) || live_ctx.peek().1 != scope_now {
        live_ctx.set((port.clone(), scope_now.clone()));
        cart.set(Vec::new());
        cart_hotel.set(None);
        pend.set(false);
    }
    let catalog = use_resource(move || {
        async move {
            let (p, scope) = live_ctx.read().clone();
            (scope, p.catalog().await)
        }
    });
    let want = property_id.clone();
    let record = use_resource(move || {
        let want = want.clone();
        async move {
            let (p, scope) = live_ctx.read().clone();
            let wanted = applied.read().clone();
            let out = match search_ready(&wanted) {
                true => p.get_hotel(&wanted, &want).await,
                false => Ok(None),
            };
            (scope, out)
        }
    });
    let got = record.read();
    let got_catalog = catalog.read();
    let catalog_ready_now = matches!(
        scoped_view((*got_catalog).as_ref(), &scope_now),
        View::Ready(_)
    );
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_catalog = Callback::new(move |_: ()| {
        let mut c = catalog;
        c.restart();
    });
    let apply = Callback::new(move |_: ()| {
        if let Some(message) = search_block(*pend.read()) {
            search_error.set(Some(message.to_owned()));
            return;
        }
        match search_of(
            &arrival.read(),
            &departure.read(),
            &adults.read(),
            &children.read(),
            &quantity.read(),
        ) {
            Ok(input) => {
                if input != *applied.read() {
                    cart.set(Vec::new());
                    cart_hotel.set(None);
                }
                applied.set(input);
                search_error.set(None);
                let mut r = record;
                r.restart();
            }
            Err(error) => search_error.set(Some(error_line(&error))),
        }
    });
    let arrival_now = arrival.read().clone();
    let departure_now = departure.read().clone();
    let adults_now = adults.read().clone();
    let children_now = children.read().clone();
    let quantity_now = quantity.read().clone();
    let hotel_search_error = search_error.read().clone();
    let pend_now = *pend.read();
    let ready_now = search_ready(&applied.read());
    let today_now = today_text(now_ms());
    let payment_attempt_now = payment_attempt.read().clone();
    let attempt_present_now = matches!(payment_attempt_now, AttemptParam::Valid(_));
    let attempt_invalid_now = payment_attempt_now == AttemptParam::Invalid;
    let payment_attempt_text = match &payment_attempt_now {
        AttemptParam::Valid(found) => found.clone(),
        _ => String::new(),
    };
    let body = rsx! {
        div {
            {head("Hotel", &holding_slug)}
            {PaymentRecord(port.clone(), holding_slug.clone(), payment_attempt_text, Some(property_id.clone()))}
            if attempt_invalid_now {
                {not_found("Booking payment not found")}
            }
            if show_search(attempt_present_now || attempt_invalid_now, catalog_ready_now) {
            section { class: "bk-card", aria_label: "Search availability",
                div { class: "bk-form",
                    div {
                        label { class: "bk-label", r#for: "bk-h-arrival", "Check-in" }
                        input {
                            id: "bk-h-arrival",
                            class: "bk-input",
                            r#type: "date",
                            min: "{today_now}",
                            required: true,
                            value: "{arrival_now}",
                            oninput: move |event| {
                                arrival.set(event.value());
                                search_error.set(None);
                            },
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    event.prevent_default();
                                    apply.call(());
                                }
                            },
                        }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-h-departure", "Check-out" }
                        input {
                            id: "bk-h-departure",
                            class: "bk-input",
                            r#type: "date",
                            min: "{today_now}",
                            required: true,
                            value: "{departure_now}",
                            oninput: move |event| {
                                departure.set(event.value());
                                search_error.set(None);
                            },
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    event.prevent_default();
                                    apply.call(());
                                }
                            },
                        }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-h-adults", "Adults per room" }
                        input {
                            id: "bk-h-adults",
                            class: "bk-input",
                            r#type: "number",
                            min: "1",
                            max: "50",
                            required: true,
                            value: "{adults_now}",
                            oninput: move |event| {
                                adults.set(event.value());
                                search_error.set(None);
                            },
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    event.prevent_default();
                                    apply.call(());
                                }
                            },
                        }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-h-children", "Child ages per room" }
                        input {
                            id: "bk-h-children",
                            class: "bk-input",
                            placeholder: "e.g. 4, 9",
                            aria_describedby: "bk-h-children-help",
                            value: "{children_now}",
                            oninput: move |event| {
                                children.set(event.value());
                                search_error.set(None);
                            },
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    event.prevent_default();
                                    apply.call(());
                                }
                            },
                        }
                        p { id: "bk-h-children-help", class: "bk-muted", "Leave child ages blank for adults only. Every guest counts toward room capacity." }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-h-quantity", "Rooms per selection" }
                        input {
                            id: "bk-h-quantity",
                            class: "bk-input",
                            r#type: "number",
                            min: "1",
                            max: "20",
                            required: true,
                            value: "{quantity_now}",
                            oninput: move |event| {
                                quantity.set(event.value());
                                search_error.set(None);
                            },
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    event.prevent_default();
                                    apply.call(());
                                }
                            },
                        }
                    }
                }
                if let Some(message) = &hotel_search_error {
                    p { class: "bk-error", role: "alert", "{message}" }
                }
                button {
                    class: "bk-btn",
                    disabled: pend_now,
                    onclick: move |_| apply.call(()),
                    "Search availability"
                }
            }
            }
            if !attempt_present_now && !attempt_invalid_now {
            section { class: "bk-card", aria_label: "Hotel record",
                match scoped_view((*got_catalog).as_ref(), &scope_now) {
                    View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                    View::Fail(error) => if catalog_denied(error) {
                        not_found("Hotel not found")
                    } else {
                        fail_block(error, retry_catalog)
                    },
                    View::Ready(_) => match scoped_view((*got).as_ref(), &scope_now) {
                    View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(record)) => rsx! {
                        if record_for(record, &property_id).is_some() {
                            {hotel_view(record, &holding_slug)}
                            h3 { class: "bk-h3", "Offers" }
                            if record.offers.is_empty() {
                                p { class: "bk-muted", "No offers for these dates." }
                            } else {
                                for quote in record.offers.iter() {
                                    OfferPanel { key: "{offer_key(quote)}", port: BookPort(port.clone()), slug: holding_slug.clone(), property_id: property_id.clone(), offer: quote.clone(), content: quote.lines.first().and_then(|line| room_content_of(&record.hotel, &line.type_id).cloned()), cart: cart, cart_hotel: cart_hotel, pend: pend }
                                }
                            }
                            SelPanel { key: "sel-{property_id}", port: BookPort(port.clone()), slug: holding_slug.clone(), property_id: property_id.clone(), cart: cart, cart_hotel: cart_hotel, pend: pend }
                        } else {
                            p { class: "bk-muted", role: "status", "Loading…" }
                        }
                    },
                    View::Ready(None) => match ready_now {
                        true => not_found("Hotel not found"),
                        false => rsx! { p { class: "bk-muted", "Choose your dates and guests, then search availability." } },
                    },
                    },
                }
            }
            }
        }
    };
    guest_layout(Some(holding_slug.clone()), language, theme, body)
}

#[allow(non_snake_case)]
pub fn HotelList(port: Arc<dyn BookingPort>, holding_slug: String, search: SearchInput) -> Element {
    let language = use_signal(|| "en".to_owned());
    let theme = use_signal(|| "system".to_owned());
    let mut payment_attempt = use_signal(|| AttemptParam::Missing);
    use_future(move || async move {
        #[cfg(target_arch = "wasm32")]
        {
            let search = document::eval("return location.search;")
                .join::<String>()
                .await
                .unwrap_or_default();
            payment_attempt.set(attempt_param(&search));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = &mut payment_attempt;
        }
    });
    let mut live_ctx =
        use_signal(|| (port.clone(), booking_scope(&port, &holding_slug, "")));
    let scope_now = booking_scope(&port, &holding_slug, "");
    if !Arc::ptr_eq(&live_ctx.peek().0, &port) || live_ctx.peek().1 != scope_now {
        live_ctx.set((port.clone(), scope_now.clone()));
    }
    let catalog = use_resource(move || {
        async move {
            let (p, scope) = live_ctx.read().clone();
            (scope, p.catalog().await)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut cart = use_signal(Vec::<Sel>::new);
    let mut cart_hotel = use_signal(|| None::<String>);
    let mut pend = use_signal(|| false);
    let mut offers_intent = use_signal(|| None::<SearchInput>);
    let mut last_scope = use_signal(|| scope_now.clone());
    let scope_changed = *last_scope.peek() != scope_now;
    if scope_changed {
        last_scope.set(scope_now.clone());
        picked.set(None);
        cart.set(Vec::new());
        cart_hotel.set(None);
        offers_intent.set(None);
        pend.set(false);
    }
    let start = search_start(&search, now_ms());
    let mut applied = use_signal(|| start.clone());
    let mut arrival = use_signal(|| start.arrival.clone());
    let mut departure = use_signal(|| start.departure.clone());
    let mut adults = use_signal(|| start.adults.to_string());
    let mut children = use_signal(|| {
        start
            .child_ages
            .iter()
            .map(|age| age.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    });
    let mut quantity = use_signal(|| start.quantity.to_string());
    search_defaults_fill(
        search.clone(),
        start,
        applied,
        arrival,
        departure,
        adults,
        children,
        quantity,
    );
    let mut search_error = use_signal(|| None::<String>);
    let record = use_resource(move || {
        async move {
            let (p, scope) = live_ctx.read().clone();
            let wanted = applied.read().clone();
            let picked_now = picked.read().clone();
            let out = match (search_ready(&wanted), picked_now) {
                (true, Some(id)) => p.get_hotel(&wanted, &id).await,
                _ => Ok(None),
            };
            (scope, out)
        }
    });
    let offers_res = use_resource(move || {
        async move {
            let (p, scope) = live_ctx.read().clone();
            let want = offers_intent.read().clone();
            match want {
                Some(wanted) => (scope, p.offers(&wanted).await.map(Some)),
                None => (scope, Ok(None)),
            }
        }
    });
    let got = catalog.read();
    let (rows, hotels_now, list_error, catalog_ready_now) =
        match scoped_view((*got).as_ref(), &scope_now) {
            View::Ready(hotels) => (hotel_rows(hotels), hotels.clone(), None, true),
            View::Fail(error) => (Vec::new(), Vec::new(), Some(error.clone()), false),
            View::Wait => (Vec::new(), Vec::new(), None, false),
        };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let got_offers = offers_res.read().clone();
    let offers_searched = offers_intent.read().is_some();
    let cart_hotel_now = cart_hotel.read().clone();
    let sel_key = cart_hotel_now.clone().unwrap_or_default();
    let pend_now = *pend.read();
    let ready_now = search_ready(&applied.read());
    let retry_list = Callback::new(move |_: ()| {
        let mut c = catalog;
        c.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_offers = Callback::new(move |_: ()| {
        let mut r = offers_res;
        r.restart();
    });
    let apply = Callback::new(move |_: ()| {
        if let Some(message) = search_block(*pend.read()) {
            search_error.set(Some(message.to_owned()));
            return;
        }
        match search_of(
            &arrival.read(),
            &departure.read(),
            &adults.read(),
            &children.read(),
            &quantity.read(),
        ) {
            Ok(input) => {
                if input != *applied.read() {
                    cart.set(Vec::new());
                    cart_hotel.set(None);
                }
                offers_intent.set(Some(input.clone()));
                applied.set(input);
                search_error.set(None);
                let mut r = offers_res;
                r.restart();
            }
            Err(error) => search_error.set(Some(error_line(&error))),
        }
    });
    let arrival_now = arrival.read().clone();
    let departure_now = departure.read().clone();
    let adults_now = adults.read().clone();
    let children_now = children.read().clone();
    let quantity_now = quantity.read().clone();
    let error_now = search_error.read().clone();
    let today_now = today_text(now_ms());
    let payment_attempt_now = payment_attempt.read().clone();
    let attempt_present_now = matches!(payment_attempt_now, AttemptParam::Valid(_));
    let attempt_invalid_now = payment_attempt_now == AttemptParam::Invalid;
    let payment_attempt_text = match &payment_attempt_now {
        AttemptParam::Valid(found) => found.clone(),
        _ => String::new(),
    };
    let body = rsx! {
        div {
            {head("Hotels", &holding_slug)}
            {PaymentRecord(port.clone(), holding_slug.clone(), payment_attempt_text, None)}
            if attempt_invalid_now {
                {not_found("Booking payment not found")}
            }
            if show_search(attempt_present_now || attempt_invalid_now, catalog_ready_now) {
            section { class: "bk-card", aria_label: "Search availability",
                div { class: "bk-form",
                    div {
                        label { class: "bk-label", r#for: "bk-arrival", "Check-in" }
                        input {
                            id: "bk-arrival",
                            class: "bk-input",
                            r#type: "date",
                            min: "{today_now}",
                            required: true,
                            value: "{arrival_now}",
                            oninput: move |event| {
                                arrival.set(event.value());
                                search_error.set(None);
                            },
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    event.prevent_default();
                                    apply.call(());
                                }
                            },
                        }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-departure", "Check-out" }
                        input {
                            id: "bk-departure",
                            class: "bk-input",
                            r#type: "date",
                            min: "{today_now}",
                            required: true,
                            value: "{departure_now}",
                            oninput: move |event| {
                                departure.set(event.value());
                                search_error.set(None);
                            },
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    event.prevent_default();
                                    apply.call(());
                                }
                            },
                        }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-adults", "Adults per room" }
                        input {
                            id: "bk-adults",
                            class: "bk-input",
                            r#type: "number",
                            min: "1",
                            max: "50",
                            required: true,
                            value: "{adults_now}",
                            oninput: move |event| {
                                adults.set(event.value());
                                search_error.set(None);
                            },
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    event.prevent_default();
                                    apply.call(());
                                }
                            },
                        }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-children", "Child ages per room" }
                        input {
                            id: "bk-children",
                            class: "bk-input",
                            placeholder: "e.g. 4, 9",
                            aria_describedby: "bk-children-help",
                            value: "{children_now}",
                            oninput: move |event| {
                                children.set(event.value());
                                search_error.set(None);
                            },
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    event.prevent_default();
                                    apply.call(());
                                }
                            },
                        }
                        p { id: "bk-children-help", class: "bk-muted", "Leave child ages blank for adults only. Every guest counts toward room capacity." }
                    }
                    div {
                        label { class: "bk-label", r#for: "bk-quantity", "Rooms per selection" }
                        input {
                            id: "bk-quantity",
                            class: "bk-input",
                            r#type: "number",
                            min: "1",
                            max: "20",
                            required: true,
                            value: "{quantity_now}",
                            oninput: move |event| {
                                quantity.set(event.value());
                                search_error.set(None);
                            },
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    event.prevent_default();
                                    apply.call(());
                                }
                            },
                        }
                    }
                }
                if let Some(message) = &error_now {
                    p { class: "bk-error", role: "alert", "{message}" }
                }
                button {
                    class: "bk-btn",
                    disabled: pend_now,
                    onclick: move |_| apply.call(()),
                    "Search availability"
                }
            }
            }
            if !attempt_present_now && !attempt_invalid_now {
            section { class: "bk-card", aria_label: "Hotels",
                if waiting {
                    p { class: "bk-muted", role: "status", "Loading…" }
                } else if let Some(error) = &list_error {
                    if catalog_denied(error) {
                        {not_found("Hotel not found")}
                    } else {
                        {fail_block(error, retry_list)}
                    }
                } else if rows.is_empty() {
                    p { class: "bk-muted", "Online reservations are not open yet." }
                } else {
                    div { class: "bk-rows",
                        for row in rows.iter().cloned() {
                            button {
                                r#type: "button",
                                class: if want.as_deref() == Some(row.id.as_str()) { "bk-row bk-row-active" } else { "bk-row" },
                                aria_pressed: if want.as_deref() == Some(row.id.as_str()) { "true" } else { "false" },
                                disabled: !pick_ok(pend_now),
                                onclick: move |_| {
                                    if !pick_ok(*pend.read()) {
                                        return;
                                    }
                                    let next_id = row.id.clone();
                                    if picked.read().as_deref() != Some(next_id.as_str()) {
                                        cart.set(Vec::new());
                                        cart_hotel.set(None);
                                    }
                                    picked.set(Some(next_id));
                                },
                                div {
                                    if let Some(hotel) = find_hotel(&hotels_now, &row.id) {
                                        Gallery { slug: holding_slug.clone(), images: hotel.images.clone(), compact: true, interactive: false }
                                    }
                                    div { class: "bk-row-title", "{row.title}" }
                                    div { class: "bk-row-sub", "{row.sub}" }
                                }
                            }
                        }
                    }
                }
            }
            }
            if show_record(want.is_some(), attempt_present_now || attempt_invalid_now, !catalog_ready_now) {
                section { class: "bk-card", aria_label: "Hotel record",
                    match scoped_view((*got_record).as_ref(), &scope_now) {
                        View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(record)) => rsx! {
                            if record_for(record, want.as_deref().unwrap_or_default()).is_some() {
                                {hotel_view(record, &holding_slug)}
                                if !offers_searched {
                                    h3 { class: "bk-h3", "Offers" }
                                    if record.offers.is_empty() {
                                        p { class: "bk-muted", "No offers for these dates." }
                                    } else {
                                        for quote in record.offers.iter() {
                                            OfferPanel { key: "{offer_key(quote)}", port: BookPort(port.clone()), slug: holding_slug.clone(), property_id: record.hotel.id.clone(), offer: quote.clone(), content: quote.lines.first().and_then(|line| room_content_of(&record.hotel, &line.type_id).cloned()), cart: cart, cart_hotel: cart_hotel, pend: pend }
                                        }
                                    }
                                    SelPanel { key: "sel-{record.hotel.id}", port: BookPort(port.clone()), slug: holding_slug.clone(), property_id: record.hotel.id.clone(), cart: cart, cart_hotel: cart_hotel, pend: pend }
                                }
                            } else {
                                p { class: "bk-muted", role: "status", "Loading…" }
                            }
                        },
                        View::Ready(None) => match ready_now {
                            true => not_found("Hotel not found"),
                            false => rsx! { p { class: "bk-muted", "Choose your dates and guests, then search availability." } },
                        },
                    }
                }
            }
            if offers_searched && show_search(attempt_present_now || attempt_invalid_now, catalog_ready_now) {
                section { class: "bk-card", aria_label: "Available rooms",
                    match scoped_view(got_offers.as_ref(), &scope_now) {
                        View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_offers),
                        View::Ready(None) => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                        View::Ready(Some(records)) => rsx! {
                            if records.iter().all(|record| record.offers.is_empty()) {
                                p { class: "bk-muted", "No rooms match these dates and guests. Try different dates or contact the hotel." }
                            } else {
                                for record in records.iter() {
                                    div { key: "{record.hotel.id}",
                                        h3 { class: "bk-h3", "{record.hotel.name}" }
                                        p { class: "bk-muted", "{record.hotel.address}" }
                                        for quote in record.offers.iter() {
                                            OfferPanel { key: "{offer_key(quote)}", port: BookPort(port.clone()), slug: holding_slug.clone(), property_id: record.hotel.id.clone(), offer: quote.clone(), content: quote.lines.first().and_then(|line| room_content_of(&record.hotel, &line.type_id).cloned()), cart: cart, cart_hotel: cart_hotel, pend: pend }
                                        }
                                    }
                                }
                            }
                            SelPanel { key: "sel-{sel_key}", port: BookPort(port.clone()), slug: holding_slug.clone(), property_id: cart_hotel_now.clone().unwrap_or_default(), cart: cart, cart_hotel: cart_hotel, pend: pend }
                        },
                    }
                }
            }
        }
    };
    guest_layout(Some(holding_slug.clone()), language, theme, body)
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
pub fn PaymentRecord(
    port: Arc<dyn BookingPort>,
    holding_slug: String,
    attempt: String,
    property_id: Option<String>,
) -> Element {
    let mut shown = use_signal(|| None::<PaymentStatus>);
    let mut poll_err = use_signal(|| None::<BookingError>);
    let mut step = use_signal(|| 0u64);
    let mut done = use_signal(|| 0u64);
    let mut live_ctx = use_signal(|| {
        (
            port.clone(),
            booking_scope(&port, &attempt, property_id.as_deref().unwrap_or_default()),
        )
    });
    let scope_now = booking_scope(&port, &attempt, property_id.as_deref().unwrap_or_default());
    if !Arc::ptr_eq(&live_ctx.peek().0, &port) || live_ctx.peek().1 != scope_now {
        live_ctx.set((port.clone(), scope_now.clone()));
        shown.set(None);
        poll_err.set(None);
        step.set(0);
        done.set(0);
    }
    let want = attempt.clone();
    let prop = property_id.clone();
    let record = use_resource(move || {
        let want = want.clone();
        let prop = prop.clone();
        async move {
            let (p, scope) = live_ctx.read().clone();
            let out = match attempt_ok(&want) {
                true => p.payment_status(&want, prop.as_deref()).await,
                false => Ok(None),
            };
            (scope, out)
        }
    });
    let poll_attempt = attempt.clone();
    let poll_prop = property_id.clone();
    let poll = use_resource(move || {
        let poll_attempt = poll_attempt.clone();
        let poll_prop = poll_prop.clone();
        async move {
            let (p, scope) = live_ctx.read().clone();
            if step.read().clone() == 0 {
                (scope, None)
            } else {
                wait_ms(5000).await;
                (
                    scope,
                    Some(p.payment_status(&poll_attempt, poll_prop.as_deref()).await),
                )
            }
        }
    });
    let effect_scope = scope_now.clone();
    let effect_attempt = attempt.clone();
    let effect_prop = property_id.clone();
    use_effect(move || {
        let got_record = record.read();
        if shown.read().is_none() {
            if let View::Ready(Some(found)) =
                scoped_view((*got_record).as_ref(), &effect_scope)
            {
                if shown_for(found, &effect_attempt, effect_prop.as_deref()).is_some() {
                    shown.set(Some(found.clone()));
                }
            }
        }
        let Some(cur) = shown.read().clone() else {
            return;
        };
        let now = step.read().clone();
        let got_poll = poll.read();
        match scoped_state((*got_poll).as_ref(), &effect_scope) {
            Some(Ok(Some(next))) if now != 0 && done.read().clone() != now => {
                done.set(now);
                if pin_ok(&cur, next) {
                    shown.set(Some(next.clone()));
                    poll_err.set(None);
                } else {
                    poll_err.set(Some(BookingError::Unavailable(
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
            Some(Ok(None)) if now != 0 && done.read().clone() != now => {
                done.set(now);
                let error =
                    BookingError::Unavailable("Payment status unavailable".to_owned());
                poll_err.set(Some(error.clone()));
                if polls(&cur) && auto_poll(&error) {
                    step.set(now + 1);
                    let mut r = poll;
                    r.restart();
                }
            }
            Some(Err(error)) if now != 0 && done.read().clone() != now => {
                done.set(now);
                let error = error.clone();
                poll_err.set(Some(error.clone()));
                if polls(&cur) && auto_poll(&error) {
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
    let shown_now = shown
        .read()
        .clone()
        .and_then(|status| shown_for(&status, &attempt, property_id.as_deref()).cloned());
    let poll_err_now = poll_err.read().clone();
    if !attempt_ok(&attempt) {
        return rsx! {};
    }
    rsx! {
        div { class: "bk-root",
            style { "{CSS}" }
            {head("Booking payment", &holding_slug)}
            section { class: "bk-card", aria_label: "Booking payment",
                match scoped_view((*got).as_ref(), &scope_now) {
                    View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(_)) => rsx! {
                        if let Some(status) = &shown_now {
                            {payment_view(status, &holding_slug)}
                            if polls(status) && !matches!(poll_err_now, Some(BookingError::Unauthorized)) {
                                p { class: "bk-muted", role: "status", "Checking again automatically…" }
                            }
                        } else {
                            p { class: "bk-muted", role: "status", "Loading…" }
                        }
                        if let Some(error) = &poll_err_now {
                            p { class: "bk-error", role: "alert", "{error_line(error)}" }
                            if matches!(error, BookingError::Unauthorized) {
                                button {
                                    class: "bk-btn bk-btn-ghost",
                                    onclick: move |_| retry_poll.call(()),
                                    "Try again"
                                }
                            }
                        }
                    },
                    View::Ready(None) => not_found("Booking payment not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ManageRecord(port: Arc<dyn BookingPort>, holding_slug: String, token: String) -> Element {
    let language = use_signal(|| "en".to_owned());
    let theme = use_signal(|| "system".to_owned());
    let mut effective = use_signal(|| manage_token(&token, None, None));
    let mut opened = use_signal(|| None::<String>);
    let mut live_ctx =
        use_signal(|| (port.clone(), booking_scope(&port, &holding_slug, &token)));
    let scope_now = booking_scope(&port, &holding_slug, &token);
    let switched = !Arc::ptr_eq(&live_ctx.peek().0, &port) || live_ctx.peek().1 != scope_now;
    if switched {
        live_ctx.set((port.clone(), scope_now.clone()));
        opened.set(None);
    }
    let seeded = manage_effective(&token, effective.peek().as_deref(), switched);
    if effective.peek().as_deref() != seeded.as_deref() {
        effective.set(seeded);
    }
    let slug_for_resolve = holding_slug.clone();
    let prop_for_resolve = token.clone();
    let scope_for_resolve = live_ctx.peek().1.clone();
    let token_for_resolve = effective.peek().clone();
    use_future(move || {
        let slug = slug_for_resolve.clone();
        let prop = prop_for_resolve.clone();
        let start_scope = scope_for_resolve.clone();
        let start_token = token_for_resolve.clone();
        async move {
            #[cfg(target_arch = "wasm32")]
            {
                let hash = document::eval("return location.hash;")
                    .join::<String>()
                    .await
                    .unwrap_or_default();
                let key_js =
                    serde_json::to_string(&access_key(&slug)).unwrap_or_else(|_| "\"\"".to_owned());
                let stored = document::eval(&format!(
                    "return (()=>{{try{{return sessionStorage.getItem({key_js})}}catch{{return null}}}})();"
                ))
                .join::<serde_json::Value>()
                .await
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned));
                let resolved = manage_token(&prop, Some(&hash), stored.as_deref());
                if !resolve_live(
                    &start_scope,
                    &live_ctx.peek().1,
                    start_token.as_deref(),
                    effective.peek().as_deref(),
                ) {
                    return;
                }
                if let Some(found) = hash_token(&hash) {
                    if let Ok(token_js) = serde_json::to_string(&found) {
                        let _ = document::eval(&format!(
                            "(()=>{{try{{sessionStorage.setItem({key_js},{token_js})}}catch{{}}}})()"
                        ))
                        .join::<serde_json::Value>()
                        .await;
                    }
                } else if hash_clears_token(&hash) {
                    let _ = document::eval(&format!(
                        "(()=>{{try{{sessionStorage.removeItem({key_js})}}catch{{}}}})()"
                    ))
                    .join::<serde_json::Value>()
                    .await;
                }
                if !resolve_live(
                    &start_scope,
                    &live_ctx.peek().1,
                    start_token.as_deref(),
                    effective.peek().as_deref(),
                ) {
                    return;
                }
                if hash_params(&hash)
                    .iter()
                    .any(|(name, _)| percent_decode(name).as_deref() == Some("token"))
                {
                    let rest = hash_without_token(&hash);
                    let suffix = match rest.is_empty() {
                        true => String::new(),
                        false => format!("#{rest}"),
                    };
                    if let Ok(suffix_js) = serde_json::to_string(&suffix) {
                        let _ = document::eval(&format!(
                            "history.replaceState(history.state,'',location.pathname+location.search+{suffix_js})"
                        ))
                        .join::<serde_json::Value>()
                        .await;
                    }
                }
                if !resolve_live(
                    &start_scope,
                    &live_ctx.peek().1,
                    start_token.as_deref(),
                    effective.peek().as_deref(),
                ) {
                    return;
                }
                effective.set(resolved);
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let _ = (&slug, &prop, &mut effective, &start_scope, &start_token);
            }
        }
    });
    let record = use_resource(move || {
        async move {
            let (p, scope) = live_ctx.read().clone();
            let eff = effective.read().clone();
            let out = match eff {
                Some(want) => p.manage(&want).await,
                None => Err(BookingError::Unauthorized),
            };
            (scope, out)
        }
    });
    let document = use_resource(move || {
        async move {
            let (p, scope) = live_ctx.read().clone();
            let opened_now = opened.read().clone();
            let eff = effective.read().clone();
            let out = match (opened_now, eff) {
                (Some(id), Some(doc_token)) => p.document(&doc_token, &id).await,
                (Some(_), None) => Err(BookingError::Unauthorized),
                (None, _) => Ok(None),
            };
            (scope, out)
        }
    });
    let got = record.read();
    let got_document = document.read();
    let record_revoked = matches!(
        scoped_view((*got).as_ref(), &scope_now),
        View::Fail(error) if *error == BookingError::Unauthorized
    );
    let reject_scope = scope_now.clone();
    let reject_key = access_key(&holding_slug);
    use_effect(move || {
        let got = record.read();
        let View::Fail(error) = scoped_view((*got).as_ref(), &reject_scope) else {
            return;
        };
        let Some(bad) = clear_on_reject(error, effective.peek().as_deref()) else {
            return;
        };
        effective.set(None);
        opened.set(None);
        #[cfg(target_arch = "wasm32")]
        {
            let key_now = reject_key.clone();
            spawn(async move {
                if let (Ok(key_js), Ok(token_js)) = (
                    serde_json::to_string(&key_now),
                    serde_json::to_string(&bad),
                ) {
                    let _ = document::eval(&format!(
                        "(()=>{{try{{if(sessionStorage.getItem({key_js})==={token_js}){{sessionStorage.removeItem({key_js})}}}}catch{{}}}})()"
                    ))
                    .join::<serde_json::Value>()
                    .await;
                }
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (&reject_key, &bad);
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_document = Callback::new(move |_: ()| {
        let mut r = document;
        r.restart();
    });
    let open_doc = Callback::new(move |id: String| {
        opened.set(Some(id));
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let want_document = opened.read().clone();
    let panel_token = effective.read().clone().unwrap_or_default();
    let body = rsx! {
        div {
            {head("Your stay", &holding_slug)}
            section { class: "bk-card", aria_label: "Your booking",
                match scoped_view((*got).as_ref(), &scope_now) {
                    View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                    View::Fail(error) => rsx! {
                        {fail_block(error, retry)}
                        RecoverPanel { port: BookPort(port.clone()) }
                    },
                    View::Ready(booking) => rsx! {
                        ManagePanel { key: "{panel_token}-{booking.id}-{booking.number}", port: BookPort(port.clone()), token: effective.read().clone().unwrap_or_default(), booking: booking.clone(), refresh: refresh, open_doc: open_doc }
                        RecoverPanel { port: BookPort(port.clone()) }
                    },
                }
            }
            if want_document.is_some() && !record_revoked {
                section { class: "bk-card", aria_label: "Booking document",
                    match scoped_view((*got_document).as_ref(), &scope_now) {
                        View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_document),
                        View::Ready(Some(document)) => document_view(document),
                        View::Ready(None) => not_found("Document not found"),
                    }
                }
            }
        }
    };
    guest_layout(Some(holding_slug.clone()), language, theme, body)
}

#[allow(non_snake_case)]
pub fn DocumentRecord(
    port: Arc<dyn BookingPort>,
    holding_slug: String,
    token: String,
    document_id: String,
) -> Element {
    let language = use_signal(|| "en".to_owned());
    let theme = use_signal(|| "system".to_owned());
    let mut live_ctx =
        use_signal(|| (port.clone(), booking_scope(&port, &token, &document_id)));
    let scope_now = booking_scope(&port, &token, &document_id);
    if !Arc::ptr_eq(&live_ctx.peek().0, &port) || live_ctx.peek().1 != scope_now {
        live_ctx.set((port.clone(), scope_now.clone()));
    }
    let want_token = token.clone();
    let want_doc = document_id.clone();
    let record = use_resource(move || {
        let want_token = want_token.clone();
        let want_doc = want_doc.clone();
        async move {
            let (p, scope) = live_ctx.read().clone();
            (scope, p.document(&want_token, &want_doc).await)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let body = rsx! {
        div {
            {head("Booking document", &holding_slug)}
            section { class: "bk-card", aria_label: "Booking document",
                match scoped_view((*got).as_ref(), &scope_now) {
                    View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(document)) => document_view(document),
                    View::Ready(None) => not_found("Document not found"),
                }
            }
        }
    };
    guest_layout(Some(holding_slug.clone()), language, theme, body)
}

#[allow(non_snake_case)]
pub fn RecoverRecord(port: Arc<dyn BookingPort>, holding_slug: String) -> Element {
    let language = use_signal(|| "en".to_owned());
    let theme = use_signal(|| "system".to_owned());
    let body = rsx! {
        div {
            {head("Find your booking", &holding_slug)}
            section { class: "bk-card", aria_label: "Find your booking",
                RecoverPanel { port: BookPort(port) }
            }
        }
    };
    guest_layout(Some(holding_slug.clone()), language, theme, body)
}

fn directory_row_view(entry: &DirectoryEntry, view_label: &str, manage_label: &str) -> Element {
    let (hotel_href, manage_href) = directory_links(entry);
    let supported = directory_supported(entry);
    rsx! {
        div { class: "bk-row-static",
            div {
                if supported {
                    Gallery { slug: entry.slug.clone(), images: entry.images.clone(), compact: true, interactive: true }
                }
                if supported {
                    div { class: "bk-row-title",
                        a { href: "{hotel_href}", "{entry.name}" }
                    }
                } else {
                    div { class: "bk-row-title", "{entry.name}" }
                }
                div { class: "bk-row-sub", "{entry.description}" }
                div { class: "bk-row-sub", "{entry.address}" }
                if supported {
                    div { class: "bk-actions",
                        a { class: "bk-btn bk-btn-ghost", href: "{manage_href}", "{manage_label}" }
                        a { class: "bk-btn", href: "{hotel_href}", "{view_label}" }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DirectoryRecord(port: Arc<dyn BookingPort>, product: Option<String>) -> Element {
    let language = use_signal(|| "en".to_owned());
    let theme = use_signal(|| "system".to_owned());
    shell_sync(language, theme);
    let mut live_product = use_signal(|| product.clone());
    if live_product.peek().as_deref() != product.as_deref() {
        live_product.set(product.clone());
    }
    let mut live_ctx = use_signal(|| {
        (
            port.clone(),
            booking_scope(&port, product.as_deref().unwrap_or_default(), ""),
        )
    });
    let scope_now = booking_scope(&port, product.as_deref().unwrap_or_default(), "");
    if !Arc::ptr_eq(&live_ctx.peek().0, &port) || live_ctx.peek().1 != scope_now {
        live_ctx.set((port.clone(), scope_now.clone()));
    }
    let entries = use_resource(move || {
        async move {
            let (p, scope) = live_ctx.read().clone();
            let prod = live_product.read().clone();
            let out = match booking_host_allowed(prod.as_deref()) {
                true => p.directory().await,
                false => Ok(Vec::new()),
            };
            (scope, out)
        }
    });
    let allowed = booking_host_allowed(product.as_deref());
    let got = entries.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = entries;
        r.restart();
    });
    let lang = language.read().clone();
    let eyebrow = directory_text(&lang, "eyebrow");
    let title = directory_text(&lang, "title");
    let intro = directory_text(&lang, "intro");
    let hotels_label = directory_text(&lang, "hotels");
    let view_label = directory_text(&lang, "view");
    let manage_label = manage_text(&lang);
    let empty_title = directory_text(&lang, "empty_title");
    let empty_body = directory_text(&lang, "empty_body");
    rsx! {
        div { class: "bk-root",
            style { "{CSS}" }
            {shell_head(None, language, theme)}
            if allowed {
                div { class: "bk-head",
                    p { class: "bk-eyebrow", "{eyebrow}" }
                    h1 { class: "bk-title", "{title}" }
                    p { class: "bk-muted", "{intro}" }
                }
                section { class: "bk-card", aria_label: "{hotels_label}",
                    h2 { class: "bk-h2", "{hotels_label}" }
                    match scoped_view((*got).as_ref(), &scope_now) {
                        View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(rows) => rsx! {
                            if rows.is_empty() {
                                h3 { class: "bk-h3", "{empty_title}" }
                                p { class: "bk-muted", "{empty_body}" }
                            } else {
                                div { class: "bk-rows",
                                    for entry in rows.iter() {
                                        div { key: "{entry.slug}:{entry.id}",
                                            {directory_row_view(entry, view_label, manage_label)}
                                        }
                                    }
                                }
                            }
                        },
                    }
                }
            } else {
                {not_found("Hotel not found")}
            }
            {shell_foot(&lang)}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> GuestDocument {
        GuestDocument {
            number: "../PMS#1\\x".to_owned(),
            kind: "invoice".to_owned(),
            issued_at: 1793200000,
            date: "2026-11-01".to_owned(),
            hotel: "<script>alert(1)</script>".to_owned(),
            currency: "THB".to_owned(),
            guest: "A & B \"Co\" 'x'".to_owned(),
            guest_account: "<Ada>".to_owned(),
            amount: 300000,
            due_at_issue: 0,
            entries: vec![DocumentEntry {
                date: "2026-11-01".to_owned(),
                description: "<b>Room</b> & spa".to_owned(),
                net: 250000,
                service: 15000,
                tax: 35000,
                total: 300000,
            }],
        }
    }

    #[test]
    fn doc_html_escapes_hostile_fields_and_breaks_down_totals() {
        let html = doc_html(&doc());
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("A &amp; B &quot;Co&quot; &#39;x&#39;"));
        assert!(html.contains("&lt;Ada&gt;"));
        assert!(html.contains("&lt;b&gt;Room&lt;/b&gt; &amp; spa"));
        assert!(html.contains("<th>Net</th><th>Service</th><th>Tax</th><th>Total</th>"));
        assert!(html.contains("2,500.00 THB"));
        assert!(html.contains("Total 3,000.00 THB"));
        assert!(html.contains("Balance due at issue 0.00 THB"));
        assert!(html.contains("Print command"));
    }

    #[test]
    fn doc_filename_sanitizes_separators() {
        assert_eq!(doc_filename(&doc()), "-PMS#1-x.html");
        let mut blank = doc();
        blank.number = "...".to_owned();
        assert_eq!(doc_filename(&blank), "document.html");
        let mut plain = doc();
        plain.number = "PMS-doc-1".to_owned();
        assert_eq!(doc_filename(&plain), "PMS-doc-1.html");
    }

    #[test]
    fn doc_href_percent_encodes_markup() {
        let href = doc_href(&doc());
        assert!(href.starts_with("data:text/html;charset=utf-8,"));
        assert!(!href.contains('<'));
        assert!(!href.contains('#'));
        assert!(href.contains("%3C"));
        assert!(href.contains("PMS%231"));
    }

    #[test]
    fn drafts_dirty_tracks_baseline_changes() {
        let draft = |arrival: &str, rate_id: &str| EditDraft {
            stay_id: "room-1".to_owned(),
            arrival: arrival.to_owned(),
            departure: "2026-11-03".to_owned(),
            rate_id: rate_id.to_owned(),
            type_id: "deluxe".to_owned(),
        };
        let baseline = vec![draft("2026-11-01", "flex")];
        assert!(!drafts_dirty(&baseline, &baseline.clone()));
        assert!(!drafts_dirty(&[], &[]));
        assert!(drafts_dirty(&baseline, &[draft("2026-11-02", "flex")]));
        assert!(drafts_dirty(&baseline, &[draft("2026-11-01", "std")]));
        assert!(drafts_dirty(
            &baseline,
            &[
                draft("2026-11-01", "flex"),
                EditDraft {
                    stay_id: "room-2".to_owned(),
                    ..draft("2026-11-01", "flex")
                }
            ]
        ));
        let mut reverted = baseline.clone();
        reverted[0].arrival = "2026-11-02".to_owned();
        assert!(drafts_dirty(&baseline, &reverted));
        reverted[0].arrival = "2026-11-01".to_owned();
        assert!(!drafts_dirty(&baseline, &reverted));
    }

    #[test]
    fn drafts_for_keeps_own_rate_when_not_editable() {
        let room = |id: &str, rate_id: &str| ManagedRoom {
            id: id.to_owned(),
            type_id: "deluxe".to_owned(),
            rate_id: rate_id.to_owned(),
            room_name: "Deluxe".to_owned(),
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-03".to_owned(),
            adults: 2,
            child_ages: Vec::new(),
            state: "reserved".to_owned(),
            nights: Vec::new(),
            policy_text: None,
        };
        let booking = ManagedBooking {
            id: "res-1".to_owned(),
            number: "BKG-1".to_owned(),
            state: "confirmed".to_owned(),
            version: 2,
            hotel_id: "hotel-1".to_owned(),
            hotel_name: "Hotel".to_owned(),
            hotel_address: String::new(),
            hotel_email: String::new(),
            hotel_phone: String::new(),
            guest_name: "Ada".to_owned(),
            guest_email: "ada@example.com".to_owned(),
            currency: "THB".to_owned(),
            total: 0,
            payment_state: "received".to_owned(),
            history: Vec::new(),
            rooms: vec![room("room-1", "flex"), room("room-2", "gone")],
            purchases: Purchases {
                new_work: true,
                settle_existing: true,
                history: true,
            },
            editable_rates: vec![ManageRate {
                id: "flex".to_owned(),
                type_id: "deluxe".to_owned(),
                name: "Flexible".to_owned(),
                room_name: "Deluxe".to_owned(),
            }],
            refund_state: None,
            refunds: Vec::new(),
            documents: Vec::new(),
            due_at_hotel: 0,
            pending_change: None,
        };
        let drafts = drafts_for(
            &booking,
            &["room-1".to_owned(), "room-2".to_owned()],
            ChangeKind::Change,
        );
        assert_eq!(drafts.len(), 2);
        assert_eq!(drafts[0].stay_id, "room-1");
        assert_eq!(drafts[0].rate_id, "flex");
        assert_eq!(drafts[0].type_id, "deluxe");
        assert_eq!(drafts[1].stay_id, "room-2");
        assert_eq!(drafts[1].rate_id, "gone");
        assert_eq!(drafts[1].type_id, "deluxe");
        let cancel_drafts = drafts_for(
            &booking,
            &["room-1".to_owned(), "room-2".to_owned()],
            ChangeKind::Cancel,
        );
        assert_eq!(cancel_drafts.len(), 2);
        assert_eq!(cancel_drafts[0].stay_id, "room-1");
        assert_eq!(cancel_drafts[0].rate_id, "flex");
        assert_eq!(cancel_drafts[1].stay_id, "room-2");
        assert_eq!(cancel_drafts[1].rate_id, "gone");
        assert_eq!(cancel_drafts[1].type_id, "deluxe");
        let bare = ManagedBooking {
            editable_rates: Vec::new(),
            ..booking
        };
        let bare_drafts = drafts_for(&bare, &["room-1".to_owned()], ChangeKind::Change);
        assert_eq!(bare_drafts.len(), 1);
        assert_eq!(bare_drafts[0].rate_id, "flex");
        assert_eq!(bare_drafts[0].type_id, "deluxe");
        assert_eq!(
            drafts_for(&bare, &["room-1".to_owned()], ChangeKind::Cancel).len(),
            1
        );
    }

    #[test]
    fn rate_for_prefers_editable_then_draft_pair() {
        let booking = ManagedBooking {
            editable_rates: vec![ManageRate {
                id: "flex".to_owned(),
                type_id: "deluxe".to_owned(),
                name: "Flexible".to_owned(),
                room_name: "Deluxe".to_owned(),
            }],
            ..booking_with_pending(None)
        };
        let held = EditDraft {
            stay_id: "room-2".to_owned(),
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-03".to_owned(),
            rate_id: "gone".to_owned(),
            type_id: "suite".to_owned(),
        };
        let own = rate_for(&booking, &held);
        assert_eq!(own.id, "gone");
        assert_eq!(own.type_id, "suite");
        let picked = EditDraft {
            rate_id: "flex".to_owned(),
            type_id: "deluxe".to_owned(),
            ..held
        };
        let editable = rate_for(&booking, &picked);
        assert_eq!(editable.id, "flex");
        assert_eq!(editable.name, "Flexible");
        assert_eq!(editable.room_name, "Deluxe");
    }

    #[test]
    fn own_rate_shorten_reaches_edit_and_extension_stays_denied() {
        let room = ManagedRoom {
            id: "room-2".to_owned(),
            type_id: "suite".to_owned(),
            rate_id: "gone".to_owned(),
            room_name: "Suite".to_owned(),
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-05".to_owned(),
            adults: 2,
            child_ages: vec![7],
            state: "reserved".to_owned(),
            nights: Vec::new(),
            policy_text: None,
        };
        let booking = ManagedBooking {
            rooms: vec![room.clone()],
            purchases: Purchases {
                new_work: false,
                settle_existing: true,
                history: true,
            },
            ..booking_with_pending(None)
        };
        let drafts = drafts_for(&booking, &["room-2".to_owned()], ChangeKind::Change);
        assert_eq!(drafts.len(), 1);
        assert!(can_change(&booking, &["room-2".to_owned()]));
        let rate = rate_for(&booking, &drafts[0]);
        let shortened = edit_of(&room, &rate, "2026-11-01", "2026-11-03").expect("shorten");
        let choice = shortened.room.as_ref().expect("change room");
        assert_eq!(choice.rate_id, "gone");
        assert_eq!(choice.type_id, "suite");
        assert_eq!(choice.adults, 2);
        assert_eq!(choice.child_ages, vec![7]);
        assert!(check_edit_bounds(&room, &shortened, false).is_ok());
        assert!(check_edit_bounds(&room, &shortened, true).is_ok());
        let extended = edit_of(&room, &rate, "2026-11-01", "2026-11-07").expect("extend");
        assert_eq!(
            check_edit_bounds(&room, &extended, false),
            Err(BookingError::Invalid(
                "Existing bookings can only be shortened or cancelled. Contact the hotel for other changes."
                    .to_owned()
            ))
        );
        assert!(check_room(extended.room.as_ref().expect("change room")).is_ok());
    }

    #[test]
    fn can_change_rules_hold() {
        let room = ManagedRoom {
            id: "room-1".to_owned(),
            type_id: "deluxe".to_owned(),
            rate_id: "gone".to_owned(),
            room_name: "Deluxe".to_owned(),
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-05".to_owned(),
            adults: 2,
            child_ages: Vec::new(),
            state: "reserved".to_owned(),
            nights: Vec::new(),
            policy_text: None,
        };
        let settle_bare = ManagedBooking {
            rooms: vec![room.clone()],
            purchases: Purchases {
                new_work: false,
                settle_existing: true,
                history: true,
            },
            ..booking_with_pending(None)
        };
        assert!(can_change(&settle_bare, &["room-1".to_owned()]));
        assert!(!can_change(&settle_bare, &[]));
        assert!(!can_change(&settle_bare, &["missing".to_owned()]));
        let offered = ManageRate {
            id: "flex".to_owned(),
            type_id: "deluxe".to_owned(),
            name: "Flexible".to_owned(),
            room_name: "Deluxe".to_owned(),
        };
        let history_only = ManagedBooking {
            purchases: Purchases {
                new_work: false,
                settle_existing: false,
                history: true,
            },
            editable_rates: vec![offered.clone()],
            ..settle_bare.clone()
        };
        assert!(!can_change(&history_only, &["room-1".to_owned()]));
        let new_bare = ManagedBooking {
            purchases: Purchases {
                new_work: true,
                settle_existing: false,
                history: true,
            },
            ..settle_bare.clone()
        };
        assert!(!can_change(&new_bare, &["room-1".to_owned()]));
        let new_offered = ManagedBooking {
            editable_rates: vec![offered],
            ..new_bare.clone()
        };
        assert!(can_change(&new_offered, &["room-1".to_owned()]));
        let settle_offered = ManagedBooking {
            purchases: Purchases {
                new_work: false,
                settle_existing: true,
                history: true,
            },
            ..new_offered.clone()
        };
        assert!(can_change(&settle_offered, &["room-1".to_owned()]));
    }

    #[test]
    fn entry_line_shows_currency_breakdown() {
        let entry = DocumentEntry {
            date: "2026-11-01".to_owned(),
            description: "Room".to_owned(),
            net: 250000,
            service: 15000,
            tax: 35000,
            total: 300000,
        };
        assert_eq!(
            entry_line(&entry, "THB"),
            "Net 2,500.00 THB · Service 150.00 THB · Tax 350.00 THB"
        );
    }

    #[test]
    fn cart_hotel_guard_allows_empty_and_same_hotel_only() {
        let empty: Vec<Sel> = Vec::new();
        assert!(cart_hotel_ok(&empty, None, "hotel-1").is_ok());
        assert!(cart_hotel_ok(&empty, Some("hotel-2"), "hotel-1").is_ok());
        let cart = vec![Sel {
            room: RoomChoice {
                type_id: "deluxe".to_owned(),
                rate_id: "flex".to_owned(),
                arrival: "2026-11-01".to_owned(),
                departure: "2026-11-03".to_owned(),
                adults: 2,
                child_ages: Vec::new(),
                quantity: 1,
            },
            label: "Deluxe · Flexible".to_owned(),
        }];
        assert!(cart_hotel_ok(&cart, Some("hotel-1"), "hotel-1").is_ok());
        assert_eq!(
            cart_hotel_ok(&cart, Some("hotel-2"), "hotel-1"),
            Err(BookingError::Invalid(
                "A reservation belongs to one hotel. Remove selected rooms to switch hotels."
                    .to_owned()
            ))
        );
        assert!(matches!(
            cart_hotel_ok(&cart, None, "hotel-1"),
            Err(BookingError::Invalid(_))
        ));
    }

    #[test]
    fn search_block_only_while_reserve_pending() {
        assert_eq!(search_block(false), None);
        assert_eq!(
            search_block(true),
            Some("Recover the original reservation before searching again.")
        );
    }

    #[test]
    fn pick_ok_only_when_no_reserve_pending() {
        assert!(pick_ok(false));
        assert!(!pick_ok(true));
    }

    #[test]
    fn recover_line_hides_link_text_for_unauthorized() {
        let denied = recover_line(&BookingError::Unauthorized);
        assert!(!denied.contains("link is no longer valid"));
        assert!(denied.contains("confirmation number and email"));
        assert_eq!(
            recover_line(&BookingError::NotFound),
            error_line(&BookingError::NotFound)
        );
        assert_eq!(
            recover_line(&BookingError::Unavailable("down".to_owned())),
            "down"
        );
    }

    #[test]
    fn catalog_not_found_is_denied_state_not_load_error() {
        assert!(catalog_denied(&BookingError::NotFound));
        assert!(!catalog_denied(&BookingError::Unauthorized));
        assert!(!catalog_denied(&BookingError::Unavailable("down".to_owned())));
        assert!(!catalog_denied(&BookingError::Invalid("bad".to_owned())));
        assert!(!retryable(&BookingError::NotFound));
    }

    #[test]
    fn denied_catalog_hides_hotel_record() {
        assert!(show_record(true, false, false));
        assert!(!show_record(true, false, true));
        assert!(!show_record(
            true,
            false,
            catalog_denied(&BookingError::NotFound)
        ));
        assert!(!show_record(false, false, false));
        assert!(!show_record(true, true, false));
    }

    #[test]
    fn catalog_not_ready_hides_search_and_record() {
        assert!(show_search(false, true));
        assert!(!show_search(false, false));
        assert!(!show_search(true, true));
        assert!(!show_record(true, false, !show_search(false, false)));
        assert!(show_record(true, false, !show_search(false, true)));
    }

    #[test]
    fn submit_ok_only_when_no_mutation_in_flight() {
        assert!(submit_ok(false));
        assert!(!submit_ok(true));
    }

    #[test]
    fn quote_fits_only_for_the_quoted_cart_rooms() {
        let room = |arrival: &str, quantity: i64| RoomChoice {
            type_id: "deluxe".to_owned(),
            rate_id: "flex".to_owned(),
            arrival: arrival.to_owned(),
            departure: "2026-11-03".to_owned(),
            adults: 2,
            child_ages: Vec::new(),
            quantity,
        };
        let cart = vec![Sel {
            room: room("2026-11-01", 1),
            label: "Deluxe · Flexible".to_owned(),
        }];
        assert!(quote_fits(&[room("2026-11-01", 1)], &cart));
        assert!(!quote_fits(&[room("2026-11-01", 1)], &[]));
        assert!(!quote_fits(&[room("2026-11-01", 1)], &[
            Sel {
                room: room("2026-11-02", 2),
                label: "Deluxe · Flexible".to_owned(),
            }
        ]));
        assert!(!quote_fits(&[], &cart));
    }

    fn booking_with_pending(attempt: Option<&str>) -> ManagedBooking {
        ManagedBooking {
            id: "res-1".to_owned(),
            number: "BKG-1".to_owned(),
            state: "confirmed".to_owned(),
            version: 2,
            hotel_id: "hotel-1".to_owned(),
            hotel_name: "Hotel".to_owned(),
            hotel_address: String::new(),
            hotel_email: String::new(),
            hotel_phone: String::new(),
            guest_name: "Ada".to_owned(),
            guest_email: "ada@example.com".to_owned(),
            currency: "THB".to_owned(),
            total: 0,
            payment_state: "received".to_owned(),
            history: Vec::new(),
            rooms: Vec::new(),
            purchases: Purchases {
                new_work: true,
                settle_existing: true,
                history: true,
            },
            editable_rates: Vec::new(),
            refund_state: None,
            refunds: Vec::new(),
            documents: Vec::new(),
            due_at_hotel: 0,
            pending_change: attempt.map(|token| crate::port::PendingChange {
                attempt_token: token.to_owned(),
                expires_at: 1793200000000,
            }),
        }
    }

    fn receipt(attempt: Option<&str>, url: Option<&str>) -> ChangeReceipt {
        ChangeReceipt {
            id: "res-1".to_owned(),
            number: "BKG-1".to_owned(),
            state: "payment_pending".to_owned(),
            checkout_url: url.map(|seen| seen.to_owned()),
            attempt_token: attempt.map(|seen| seen.to_owned()),
            expires_at: Some(1793200000000),
        }
    }

    #[test]
    fn checkout_continuation_only_for_still_pending_attempt() {
        let url = "https://checkout.stripe.com/pay/cs-1";
        let pending = booking_with_pending(Some("attempt-1"));
        assert_eq!(
            checkout_continuation(&receipt(Some("attempt-1"), Some(url)), &pending),
            Some(url)
        );
        assert_eq!(
            checkout_continuation(&receipt(Some("other"), Some(url)), &pending),
            None
        );
        assert_eq!(
            checkout_continuation(&receipt(Some(""), Some(url)), &pending),
            None
        );
        assert_eq!(
            checkout_continuation(&receipt(None, Some(url)), &pending),
            None
        );
        assert_eq!(
            checkout_continuation(&receipt(Some("attempt-1"), None), &pending),
            None
        );
        let settled = booking_with_pending(None);
        assert_eq!(
            checkout_continuation(&receipt(Some("attempt-1"), Some(url)), &settled),
            None
        );
    }

    #[test]
    fn pending_checkout_only_for_pending_attempt() {
        let url = "https://checkout.stripe.com/pay/cs-1";
        let status = |attempt: &str, checkout: Option<&str>| PaymentStatus {
            number: "BKG-1".to_owned(),
            state: "payment_pending".to_owned(),
            payment_state: "pay_at_hotel".to_owned(),
            hotel_id: "hotel-1".to_owned(),
            hotel_name: "Hotel".to_owned(),
            checkout_url: checkout.map(|seen| seen.to_owned()),
            management_token: None,
            refund_state: None,
            attempt_token: attempt.to_owned(),
            expires_at: 1793200000000,
        };
        let pending = booking_with_pending(Some("attempt-1"));
        assert_eq!(
            pending_checkout(&status("attempt-1", Some(url)), &pending),
            Some(url)
        );
        assert_eq!(pending_checkout(&status("other", Some(url)), &pending), None);
        assert_eq!(pending_checkout(&status("", Some(url)), &pending), None);
        assert_eq!(pending_checkout(&status("attempt-1", None), &pending), None);
        let settled = booking_with_pending(None);
        assert_eq!(
            pending_checkout(&status("attempt-1", Some(url)), &settled),
            None
        );
    }

    fn pay_status(attempt: &str, number: &str, hotel: &str, state: &str) -> PaymentStatus {
        PaymentStatus {
            number: number.to_owned(),
            state: state.to_owned(),
            payment_state: "pay_at_hotel".to_owned(),
            hotel_id: hotel.to_owned(),
            hotel_name: "Hotel".to_owned(),
            checkout_url: Some("https://checkout.stripe.com/pay/cs-1".to_owned()),
            management_token: None,
            refund_state: None,
            attempt_token: attempt.to_owned(),
            expires_at: 1793200000000,
        }
    }

    #[test]
    fn pending_status_pins_attempt_number_and_hotel() {
        let pending = booking_with_pending(Some("attempt-1"));
        let pinned = pay_status("attempt-1", "BKG-1", "hotel-1", "payment_pending");
        assert_eq!(pending_status(&pending, &pinned), Some(&pinned));
        assert_eq!(
            pending_status(&pending, &pay_status("attempt-1", "BKG-2", "hotel-1", "payment_pending")),
            None
        );
        assert_eq!(
            pending_status(&pending, &pay_status("attempt-1", "BKG-1", "hotel-2", "payment_pending")),
            None
        );
        assert_eq!(
            pending_status(&pending, &pay_status("other", "BKG-1", "hotel-1", "payment_pending")),
            None
        );
        assert_eq!(
            pending_status(&pending, &pay_status("", "BKG-1", "hotel-1", "payment_pending")),
            None
        );
        let settled = booking_with_pending(None);
        assert_eq!(pending_status(&settled, &pinned), None);
    }

    #[test]
    fn pending_key_only_for_pinned_status_and_tracks_state() {
        let pending = booking_with_pending(Some("attempt-1"));
        let waiting = pay_status("attempt-1", "BKG-1", "hotel-1", "payment_pending");
        let settled = pay_status("attempt-1", "BKG-1", "hotel-1", "confirmed");
        assert_eq!(
            pending_key(&pending, &waiting),
            pending_key(&pending, &pay_status("attempt-1", "BKG-1", "hotel-1", "payment_pending"))
        );
        assert_ne!(
            pending_key(&pending, &waiting),
            pending_key(&pending, &settled)
        );
        assert_eq!(
            pending_key(&pending, &pay_status("attempt-1", "BKG-2", "hotel-1", "confirmed")),
            None
        );
        assert_eq!(
            pending_key(&pending, &pay_status("attempt-1", "BKG-1", "hotel-2", "confirmed")),
            None
        );
        let done = booking_with_pending(None);
        assert_eq!(pending_key(&done, &settled), None);
    }

    #[test]
    fn pending_checkout_requires_pinned_number_and_hotel() {
        let url = "https://checkout.stripe.com/pay/cs-1";
        let pending = booking_with_pending(Some("attempt-1"));
        assert_eq!(
            pending_checkout(&pay_status("attempt-1", "BKG-1", "hotel-1", "confirmed"), &pending),
            Some(url)
        );
        assert_eq!(
            pending_checkout(&pay_status("attempt-1", "BKG-2", "hotel-1", "confirmed"), &pending),
            None
        );
        assert_eq!(
            pending_checkout(&pay_status("attempt-1", "BKG-1", "hotel-2", "confirmed"), &pending),
            None
        );
    }

    #[test]
    fn checkout_continuation_pins_receipt_identity() {
        let url = "https://checkout.stripe.com/pay/cs-1";
        let pending = booking_with_pending(Some("attempt-1"));
        let mut wrong_id = receipt(Some("attempt-1"), Some(url));
        wrong_id.id = "res-2".to_owned();
        assert_eq!(checkout_continuation(&wrong_id, &pending), None);
        let mut wrong_number = receipt(Some("attempt-1"), Some(url));
        wrong_number.number = "BKG-2".to_owned();
        assert_eq!(checkout_continuation(&wrong_number, &pending), None);
    }

    #[test]
    fn refresh_gates_follow_proven_rejection_and_first_invocation() {
        let quoted = BookingError::QuoteRejected("quote changed".to_owned());
        let stale = BookingError::ProposalStale("proposal stale".to_owned());
        assert!(quote_refresh(&quoted, false));
        assert!(!quote_refresh(&quoted, true));
        assert!(!quote_refresh(&stale, false));
        assert!(!quote_refresh(&BookingError::Conflict("changed".to_owned()), false));
        assert!(!quote_refresh(&BookingError::Invalid("bad".to_owned()), false));
        assert!(!quote_refresh(&BookingError::Unavailable("down".to_owned()), false));
        assert!(confirm_refresh(&stale, false));
        assert!(!confirm_refresh(&stale, true));
        assert!(!confirm_refresh(&quoted, false));
        assert!(!confirm_refresh(&BookingError::Conflict("changed".to_owned()), false));
        assert_eq!(error_line(&quoted), "quote changed");
        assert_eq!(error_line(&stale), "proposal stale");
        assert!(!retryable(&quoted));
        assert!(!retryable(&stale));
    }

    #[test]
    fn definitive_errors_offer_discard_not_replay() {
        assert!(definitive(&BookingError::Invalid("bad".to_owned())));
        assert!(definitive(&BookingError::QuoteRejected("changed".to_owned())));
        assert!(definitive(&BookingError::ProposalStale("stale".to_owned())));
        assert!(definitive(&BookingError::Conflict("changed".to_owned())));
        assert!(definitive(&BookingError::Unauthorized));
        assert!(definitive(&BookingError::NotFound));
        assert!(!definitive(&BookingError::Unavailable("down".to_owned())));
    }

    #[test]
    fn reserve_discard_only_after_definitive_rejection_without_quote_refresh() {
        assert!(reserve_discard(&BookingError::Invalid("bad".to_owned()), false));
        assert!(reserve_discard(
            &BookingError::Conflict("changed".to_owned()),
            false
        ));
        assert!(reserve_discard(&BookingError::Unauthorized, false));
        assert!(reserve_discard(&BookingError::NotFound, false));
        assert!(reserve_discard(
            &BookingError::ProposalStale("stale".to_owned()),
            true
        ));
        assert!(reserve_discard(
            &BookingError::QuoteRejected("changed".to_owned()),
            true
        ));
        assert!(!reserve_discard(
            &BookingError::QuoteRejected("changed".to_owned()),
            false
        ));
        assert!(!reserve_discard(
            &BookingError::Unavailable("down".to_owned()),
            false
        ));
        assert!(!reserve_discard(
            &BookingError::Unavailable("down".to_owned()),
            true
        ));
    }

    #[test]
    fn write_revoked_only_on_unauthorized_write_errors() {
        assert!(!write_revoked(&None, &None, &None));
        assert!(write_revoked(
            &Some(BookingError::Unauthorized),
            &None,
            &None
        ));
        assert!(write_revoked(
            &None,
            &Some(BookingError::Unauthorized),
            &None
        ));
        assert!(write_revoked(
            &None,
            &None,
            &Some(BookingError::Unauthorized)
        ));
        assert!(!write_revoked(
            &Some(BookingError::Unavailable("down".to_owned())),
            &None,
            &None
        ));
        assert!(!write_revoked(
            &None,
            &Some(BookingError::Invalid("bad".to_owned())),
            &None
        ));
        assert!(!write_revoked(
            &None,
            &None,
            &Some(BookingError::Conflict("changed".to_owned()))
        ));
    }

    #[test]
    fn night_amounts_scale_every_component_by_quantity() {
        let night = Night {
            date: "2026-11-01".to_owned(),
            net: 250000,
            service: 15000,
            tax: 35000,
            total: 300000,
        };
        assert_eq!(night_amounts(1, &night), (250000, 15000, 35000, 300000));
        assert_eq!(night_amounts(2, &night), (500000, 30000, 70000, 600000));
        assert_eq!(night_amounts(0, &night), (0, 0, 0, 0));
        let huge = Night {
            net: i64::MAX,
            service: i64::MAX,
            tax: i64::MAX,
            total: i64::MAX,
            ..night.clone()
        };
        assert_eq!(
            night_amounts(3, &huge),
            (i64::MAX, i64::MAX, i64::MAX, i64::MAX)
        );
    }

    #[test]
    fn change_due_at_hotel_sums_items_without_overflowing() {
        use crate::port::ChangeItem;
        let item = |due_at_hotel| ChangeItem {
            stay_id: "stay-1".to_owned(),
            old_total: 300000,
            new_total: 300000,
            fee: 0,
            due_at_hotel,
            due_now: 0,
            refund: 0,
            quote: None,
        };
        let quoted = |items: Vec<ChangeItem>| ChangeQuote {
            token: "proposal-1".to_owned(),
            kind: ChangeKind::Cancel,
            reservation_id: "booking-1".to_owned(),
            version: 2,
            expires_at: 1793500000,
            due_now: 0,
            refund: 0,
            fee: 0,
            items,
        };
        assert_eq!(change_due_at_hotel(&quoted(vec![])), 0);
        assert_eq!(
            change_due_at_hotel(&quoted(vec![item(10000), item(25000)])),
            35000
        );
        assert_eq!(
            change_due_at_hotel(&quoted(vec![item(i64::MAX), item(1)])),
            i64::MAX
        );
    }

    #[test]
    fn receipt_key_tracks_identity_attempt_and_state() {
        let base = receipt(Some("attempt-1"), Some("https://checkout.stripe.com/pay/cs-1"));
        assert_eq!(receipt_key(&base), receipt_key(&receipt(Some("attempt-1"), None)));
        let mut other_state = base.clone();
        other_state.state = "confirmed".to_owned();
        assert_ne!(receipt_key(&base), receipt_key(&other_state));
        let mut other_attempt = base.clone();
        other_attempt.attempt_token = Some("attempt-2".to_owned());
        assert_ne!(receipt_key(&base), receipt_key(&other_attempt));
        let mut other_id = base.clone();
        other_id.id = "res-2".to_owned();
        assert_ne!(receipt_key(&base), receipt_key(&other_id));
    }

    #[test]
    fn hash_token_reads_the_private_link_token() {
        assert_eq!(
            hash_token("#token=mgmt-1.sig"),
            Some("mgmt-1.sig".to_owned())
        );
        assert_eq!(
            hash_token("#from=pay&token=mgmt-1.sig&next=/book"),
            Some("mgmt-1.sig".to_owned())
        );
        assert_eq!(
            hash_token("token=mgmt%2D1.sig"),
            Some("mgmt-1.sig".to_owned())
        );
        assert_eq!(hash_token("#from=pay"), None);
        assert_eq!(hash_token("#token="), None);
        assert_eq!(hash_token("#token=a&token=b"), None);
        assert_eq!(hash_token("#token=has%20space"), None);
        assert_eq!(hash_token(&format!("#token={}", "x".repeat(201))), None);
    }

    #[test]
    fn hash_without_token_keeps_other_params() {
        assert_eq!(hash_without_token("#token=mgmt-1.sig"), "");
        assert_eq!(
            hash_without_token("#from=pay&token=mgmt-1.sig&next=/book"),
            "from=pay&next=/book"
        );
        assert_eq!(hash_without_token("#from=pay"), "from=pay");
        assert_eq!(hash_without_token(""), "");
    }

    #[test]
    fn manage_token_prefers_valid_prop_then_hash_then_stored() {
        assert_eq!(
            manage_token("prop-1", Some("#token=hash-1"), Some("stored-1")),
            Some("prop-1".to_owned())
        );
        assert_eq!(
            manage_token("", Some("#token=hash-1"), Some("stored-1")),
            Some("hash-1".to_owned())
        );
        assert_eq!(
            manage_token("has space", Some("#token=hash-1"), None),
            Some("hash-1".to_owned())
        );
        assert_eq!(
            manage_token("", Some("#from=pay"), Some("stored-1")),
            Some("stored-1".to_owned())
        );
        assert_eq!(manage_token("", Some("#token="), Some("")), None);
        assert_eq!(manage_token("", None, None), None);
        assert_eq!(access_key("acme"), "booking-access:acme");
    }

    #[test]
    fn empty_manage_fragment_token_clears_stored_access() {
        assert!(hash_clears_token("#token="));
        assert!(hash_clears_token("#token"));
        assert!(hash_clears_token("#from=pay&token="));
        assert!(!hash_clears_token("#from=pay"));
        assert!(!hash_clears_token("#token=mgmt-1"));
        assert_eq!(manage_token("", Some("#token="), Some("stored-1")), None);
        assert_eq!(manage_token("", Some("#token"), Some("stored-1")), None);
        assert_eq!(
            manage_token("", Some("#from=pay&token="), Some("stored-1")),
            None
        );
        assert_eq!(
            manage_token("", Some("#from=pay"), Some("stored-1")),
            Some("stored-1".to_owned())
        );
        assert_eq!(
            manage_token("", Some("#token=a&token=b"), Some("stored-1")),
            Some("stored-1".to_owned())
        );
        assert_eq!(
            manage_token("", Some("#token=hash-1"), Some("stored-1")),
            Some("hash-1".to_owned())
        );
    }

    #[test]
    fn scope_switch_drops_previous_guest_token() {
        assert_eq!(
            manage_token("mgmt-2", None, None),
            Some("mgmt-2".to_owned())
        );
        assert_eq!(manage_token("", None, None), None);
        assert_eq!(manage_token("has space", None, None), None);
        let manage = guest_manage_href("acme").expect("tenant manage href");
        assert_eq!(manage, "/book/acme/manage");
        assert!(!manage.contains("#token="));
        assert!(!manage.contains("mgmt-2"));
    }

    #[test]
    fn invalid_guest_access_clears_only_rejected_token() {
        assert_eq!(
            clear_on_reject(&BookingError::Unauthorized, Some("gone")),
            Some("gone".to_owned())
        );
        assert_eq!(clear_on_reject(&BookingError::Unauthorized, None), None);
        assert_eq!(
            clear_on_reject(
                &BookingError::Unavailable("down".to_owned()),
                Some("mgmt-1")
            ),
            None
        );
        assert_eq!(
            clear_on_reject(&BookingError::Conflict("stale".to_owned()), Some("mgmt-1")),
            None
        );
        assert_eq!(hash_without_token("#token=a&token=b&from=pay"), "from=pay");
    }

    #[test]
    fn rejected_manage_token_not_reseeded_on_rerender() {
        let mut effective = manage_effective("gone", None, true);
        assert_eq!(effective, Some("gone".to_owned()));
        assert_eq!(
            clear_on_reject(&BookingError::Unauthorized, effective.as_deref()),
            Some("gone".to_owned())
        );
        effective = None;
        assert_eq!(manage_effective("gone", effective.as_deref(), false), None);
        assert_eq!(manage_effective("gone", effective.as_deref(), false), None);
        assert_eq!(
            manage_effective("", Some("hash-1"), false),
            Some("hash-1".to_owned())
        );
        assert_eq!(
            manage_effective("mgmt-2", effective.as_deref(), true),
            Some("mgmt-2".to_owned())
        );
        assert_eq!(manage_effective("", effective.as_deref(), true), None);
    }

    #[test]
    fn manage_resolve_dropped_after_scope_switch_or_reject_clear() {
        let start_scope = "scope-acme";
        let mut effective = Some("gone".to_owned());
        let resolved = Some("gone".to_owned());
        assert!(resolve_live(
            start_scope,
            "scope-acme",
            effective.as_deref(),
            effective.as_deref()
        ));
        effective = None;
        assert!(!resolve_live(
            start_scope,
            "scope-acme",
            Some("gone"),
            effective.as_deref()
        ));
        let applied = if resolve_live(
            start_scope,
            "scope-acme",
            Some("gone"),
            effective.as_deref(),
        ) {
            resolved.clone()
        } else {
            effective.clone()
        };
        assert_eq!(applied, None);
        assert!(!resolve_live(
            start_scope,
            "scope-other",
            Some("gone"),
            Some("mgmt-2")
        ));
        assert!(!resolve_live(start_scope, "scope-other", None, None));
        assert!(resolve_live("scope-acme", "scope-acme", None, None));
        let mut pending = None::<String>;
        if resolve_live("scope-acme", "scope-acme", pending.as_deref(), pending.as_deref()) {
            pending = Some("hash-1".to_owned());
        }
        assert_eq!(pending, Some("hash-1".to_owned()));
        let captured_scope = "scope-acme";
        let captured_prop = "gone";
        let captured_token = manage_effective(captured_prop, None, true);
        let resolved_stale =
            manage_token(captured_prop, Some("#token=hash-1"), Some("stored-1"));
        let live_token = manage_effective("mgmt-2", captured_token.as_deref(), true);
        assert_eq!(resolved_stale, Some("gone".to_owned()));
        assert!(!resolve_live(
            captured_scope,
            "scope-other",
            captured_token.as_deref(),
            live_token.as_deref()
        ));
        let applied_after_switch = if resolve_live(
            captured_scope,
            "scope-other",
            captured_token.as_deref(),
            live_token.as_deref(),
        ) {
            resolved_stale.clone()
        } else {
            live_token.clone()
        };
        assert_eq!(applied_after_switch, live_token);
        assert_ne!(applied_after_switch, resolved_stale);
    }

    #[test]
    fn search_ready_only_for_a_valid_search() {
        let valid = SearchInput {
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-03".to_owned(),
            adults: 2,
            child_ages: vec![7],
            quantity: 1,
        };
        assert!(search_ready(&valid));
        let empty = SearchInput {
            arrival: String::new(),
            departure: String::new(),
            adults: 1,
            child_ages: Vec::new(),
            quantity: 1,
        };
        assert!(!search_ready(&empty));
        let reversed = SearchInput {
            departure: "2026-11-01".to_owned(),
            arrival: "2026-11-03".to_owned(),
            ..valid.clone()
        };
        assert!(!search_ready(&reversed));
    }

    #[test]
    fn shell_language_and_theme_values_are_validated() {
        assert_eq!(parse_language("th"), "th");
        assert_eq!(parse_language("en"), "en");
        assert_eq!(parse_language("fr"), "en");
        assert_eq!(parse_language(""), "en");
        assert_eq!(parse_theme("light"), "light");
        assert_eq!(parse_theme("dark"), "dark");
        assert_eq!(parse_theme("system"), "system");
        assert_eq!(parse_theme("neon"), "system");
        assert_eq!(
            language_cookie("th"),
            "erpx_booking_language=th; Path=/; Max-Age=31536000; SameSite=Lax"
        );
        assert_eq!(
            language_cookie("fr"),
            "erpx_booking_language=en; Path=/; Max-Age=31536000; SameSite=Lax"
        );
        assert_eq!(
            theme_cookie("dark"),
            "erpx_appearance=dark; Path=/; Max-Age=31536000; SameSite=Lax"
        );
        assert_eq!(
            cookie_value("other=1; erpx_booking_language=th; erpx_appearance=dark", BOOKING_LANGUAGE_COOKIE),
            Some("th".to_owned())
        );
        assert_eq!(
            cookie_value("erpx_booking_language=th", BOOKING_APPEARANCE_COOKIE),
            None
        );
        assert_eq!(cookie_value("", BOOKING_LANGUAGE_COOKIE), None);
    }

    #[test]
    fn shell_and_directory_copy_has_thai() {
        assert_eq!(brand_text("en"), "Stay with us");
        assert_eq!(brand_text("th"), "พักผ่อนกับเรา");
        assert_eq!(manage_text("th"), "จัดการการจอง");
        assert_eq!(
            footer_text("th"),
            "จองตรงกับโรงแรม · ไม่ต้องสมัครสมาชิก"
        );
        assert_eq!(nav_label("th"), "เมนูการจอง");
        assert_eq!(theme_text("th", "dark"), "มืด");
        assert_eq!(directory_text("en", "hotels"), "Our hotels");
        assert_eq!(directory_text("th", "hotels"), "โรงแรมของเรา");
        assert_eq!(
            directory_text("th", "empty_title"),
            "ยังไม่เปิดรับการจองออนไลน์"
        );
        assert_eq!(directory_text("th", "view"), "ดูโรงแรม");
        assert_eq!(directory_text("en", "missing"), "");
    }

    #[test]
    fn directory_host_gate_and_hrefs_match_legacy_paths() {
        assert!(booking_host_allowed(Some("booking")));
        assert!(!booking_host_allowed(Some("pms")));
        assert!(!booking_host_allowed(None));
        assert_eq!(brand_href(None), "/");
        assert_eq!(brand_href(Some("")), "/");
        assert_eq!(brand_href(Some("acme")), "/book/acme");
        assert_eq!(directory_hotel_href("acme", "h-1"), "/book/acme/h-1");
        assert_eq!(directory_hotel_href("acme", "h 1"), "/book/acme/h%201");
        assert_eq!(directory_manage_href("acme"), "/book/acme/manage");
    }

    #[test]
    fn attempt_and_contact_guards_reject_unsafe_values() {
        assert!(attempt_ok("pay-1.sig"));
        assert!(!attempt_ok(""));
        assert!(!attempt_ok("has space"));
        assert!(!attempt_ok("a\u{0001}b"));
        assert!(!attempt_ok(&"a".repeat(201)));
        assert_eq!(
            contact_href("stay@hotel.example"),
            Some("mailto:stay@hotel.example".to_owned())
        );
        assert_eq!(contact_href("has space@hotel.example"), None);
        assert_eq!(contact_href(""), None);
    }

    #[test]
    fn prototype_gate_is_dev_only_and_flagged() {
        assert!(prototype_allowed(false, Some("1")));
        assert!(!prototype_allowed(true, Some("1")));
        assert!(!prototype_allowed(false, Some("0")));
        assert!(!prototype_allowed(false, None));
        assert_eq!(proto_step_text(ProtoStep::Search, "en"), "Choose a room");
        assert_eq!(proto_step_text(ProtoStep::Review, "th"), "ตรวจรายการ");
        assert_eq!(proto_step_text(ProtoStep::Done, "th"), "ยืนยัน");
        assert_eq!(proto_step_text(ProtoStep::Manage, "en"), "Manage");
    }

    #[test]
    fn proto_quote_ready_only_for_a_loaded_grant() {
        assert!(!proto_quote_ready(&None));
        assert!(!proto_quote_ready(&Some(None)));
        assert!(!proto_quote_ready(&Some(Some(Err(BookingError::NotFound)))));
        let grant = QuoteGrant {
            token: "qt-1.sig".to_owned(),
            quote: Quote {
                property_id: "h-1".to_owned(),
                currency: "THB".to_owned(),
                total: 0,
                due_now: 0,
                due_at_hotel: 0,
                lines: Vec::new(),
                policy_text: None,
            },
        };
        assert!(proto_quote_ready(&Some(Some(Ok(grant)))));
    }

    #[test]
    fn query_attempt_reads_the_stripe_return_token() {
        assert_eq!(
            query_attempt("?attempt=pay-1.sig"),
            Some("pay-1.sig".to_owned())
        );
        assert_eq!(
            query_attempt("attempt=pay-1.sig"),
            Some("pay-1.sig".to_owned())
        );
        assert_eq!(
            query_attempt("?x=1&attempt=pay%2D1.sig&y=2"),
            Some("pay-1.sig".to_owned())
        );
        assert_eq!(
            query_attempt("?%61ttempt=pay-1.sig"),
            Some("pay-1.sig".to_owned())
        );
        assert_eq!(query_attempt(""), None);
        assert_eq!(query_attempt("?"), None);
        assert_eq!(query_attempt("?x=1"), None);
    }

    #[test]
    fn query_attempt_rejects_duplicates_and_unsafe_values() {
        assert_eq!(query_attempt("?attempt=a&attempt=b"), None);
        assert_eq!(query_attempt("?attempt="), None);
        assert_eq!(query_attempt("?attempt"), None);
        assert_eq!(query_attempt("?attempt=has%20space"), None);
        assert_eq!(query_attempt("?attempt=has+space"), None);
        assert_eq!(query_attempt(&format!("?attempt={}", "a".repeat(201))), None);
    }

    #[test]
    fn attempt_param_distinguishes_missing_valid_and_invalid() {
        assert_eq!(attempt_param(""), AttemptParam::Missing);
        assert_eq!(attempt_param("?"), AttemptParam::Missing);
        assert_eq!(attempt_param("?x=1"), AttemptParam::Missing);
        assert_eq!(
            attempt_param("?attempt=pay-1.sig"),
            AttemptParam::Valid("pay-1.sig".to_owned())
        );
        assert_eq!(
            attempt_param(&format!("?attempt={}", "a".repeat(200))),
            AttemptParam::Valid("a".repeat(200))
        );
        assert_eq!(attempt_param("?attempt=a&attempt=b"), AttemptParam::Invalid);
        assert_eq!(attempt_param("?attempt=%zz&attempt=ok"), AttemptParam::Invalid);
        assert_eq!(attempt_param("?attempt="), AttemptParam::Invalid);
        assert_eq!(attempt_param("?attempt"), AttemptParam::Invalid);
        assert_eq!(attempt_param("?attempt=has%20space"), AttemptParam::Invalid);
        assert_eq!(attempt_param("?attempt=%FF"), AttemptParam::Invalid);
        assert_eq!(
            attempt_param(&format!("?attempt={}", "a".repeat(201))),
            AttemptParam::Invalid
        );
        assert_eq!(
            attempt_param(&format!("?attempt={}", "😀".repeat(101))),
            AttemptParam::Invalid
        );
    }

    #[test]
    fn clock_now_returns_positive_epoch_ms() {
        let mut fut = Box::pin(clock_now());
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(&waker);
        match fut.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(value) => assert!(value > 0),
            std::task::Poll::Pending => assert!(now_ms() >= 0),
        }
    }

    #[test]
    fn proposal_expiry_follows_the_supplied_clock() {
        assert!(!proposal_expired(2_000, 1_999));
        assert!(proposal_expired(2_000, 2_000));
        assert!(proposal_expired(2_000, 2_001));
        assert!(!proposal_expired(2_000, 0));
    }

    #[test]
    fn today_text_maps_epoch_ms_to_the_utc_date() {
        assert_eq!(today_text(0), "1970-01-01");
        assert_eq!(today_text(86_399_999), "1970-01-01");
        assert_eq!(today_text(86_400_000), "1970-01-02");
        assert_eq!(today_text(-1), "1969-12-31");
        assert_eq!(today_text(1_793_200_000_000), "2026-10-28");
    }

    #[test]
    fn search_start_keeps_a_valid_search_unchanged() {
        let wanted = SearchInput {
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-03".to_owned(),
            adults: 3,
            child_ages: vec![7],
            quantity: 2,
        };
        assert_eq!(search_start(&wanted, 0), wanted);
    }

    #[test]
    fn search_start_defaults_an_empty_search_to_today_plus_one() {
        let empty = SearchInput {
            arrival: String::new(),
            departure: String::new(),
            adults: 1,
            child_ages: Vec::new(),
            quantity: 1,
        };
        let filled = search_start(&empty, 1_793_200_000_000);
        assert_eq!(filled.arrival, "2026-10-28");
        assert_eq!(filled.departure, "2026-10-29");
        assert_eq!(filled.adults, 2);
        assert_eq!(filled.quantity, 1);
        assert!(filled.child_ages.is_empty());
        assert!(search_ready(&filled));
    }

    #[test]
    fn search_start_defaults_an_invalid_search_to_today_plus_one() {
        let invalid = SearchInput {
            arrival: "2026-11-03".to_owned(),
            departure: "2026-11-01".to_owned(),
            adults: 0,
            child_ages: vec![99],
            quantity: 99,
        };
        let filled = search_start(&invalid, 1_793_200_000_000);
        assert_eq!(filled.arrival, "2026-10-28");
        assert_eq!(filled.departure, "2026-10-29");
        assert_eq!(filled.adults, 2);
        assert_eq!(filled.quantity, 1);
        assert!(search_ready(&filled));
    }

    #[test]
    fn proposal_for_pins_reservation_and_version() {
        let booking = booking_with_pending(None);
        let quoted = |reservation_id: &str, version: i64| ChangeQuote {
            token: "proposal-1".to_owned(),
            kind: ChangeKind::Change,
            reservation_id: reservation_id.to_owned(),
            version,
            expires_at: 1793500000,
            due_now: 0,
            refund: 0,
            fee: 0,
            items: Vec::new(),
        };
        let held = quoted("res-1", 2);
        assert_eq!(proposal_for(&held, &booking), Some(&held));
        assert_eq!(proposal_for(&quoted("res-2", 2), &booking), None);
        assert_eq!(proposal_for(&quoted("res-1", 3), &booking), None);
    }

    #[test]
    fn change_for_pins_booking_identity() {
        let booking = booking_with_pending(None);
        let held = receipt(Some("attempt-1"), None);
        assert_eq!(change_for(&held, &booking), Some(&held));
        let mut other_id = held.clone();
        other_id.id = "res-2".to_owned();
        assert_eq!(change_for(&other_id, &booking), None);
        let mut other_number = held.clone();
        other_number.number = "BKG-2".to_owned();
        assert_eq!(change_for(&other_number, &booking), None);
    }

    #[test]
    fn grant_for_pins_property_and_room() {
        let room = RoomChoice {
            type_id: "deluxe".to_owned(),
            rate_id: "flex".to_owned(),
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-03".to_owned(),
            adults: 2,
            child_ages: vec![7],
            quantity: 1,
        };
        let grant = QuoteGrant {
            token: "qt-1.sig".to_owned(),
            quote: Quote {
                property_id: "hotel-1".to_owned(),
                currency: "THB".to_owned(),
                total: 0,
                due_now: 0,
                due_at_hotel: 0,
                lines: vec![QuoteLine {
                    type_id: "deluxe".to_owned(),
                    rate_id: "flex".to_owned(),
                    arrival: "2026-11-01".to_owned(),
                    departure: "2026-11-03".to_owned(),
                    adults: 2,
                    child_ages: vec![7],
                    quantity: 1,
                    room_name: "Deluxe".to_owned(),
                    rate_name: "Flexible".to_owned(),
                    inclusions: String::new(),
                    total: 0,
                    due_now: 0,
                    due_at_hotel: 0,
                    nights: Vec::new(),
                }],
                policy_text: None,
            },
        };
        assert_eq!(grant_for(&grant, "hotel-1", &room), Some(&grant));
        assert_eq!(grant_for(&grant, "hotel-2", &room), None);
        let mut other_room = room.clone();
        other_room.quantity = 2;
        assert_eq!(grant_for(&grant, "hotel-1", &other_room), None);
        let mut other_line = grant.clone();
        other_line.quote.lines[0].arrival = "2026-11-02".to_owned();
        assert_eq!(grant_for(&other_line, "hotel-1", &room), None);
    }

    #[test]
    fn grant_pins_every_line_to_the_requested_rooms() {
        let room = |type_id: &str, rate_id: &str, quantity: i64| RoomChoice {
            type_id: type_id.to_owned(),
            rate_id: rate_id.to_owned(),
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-03".to_owned(),
            adults: 2,
            child_ages: vec![7],
            quantity,
        };
        let line = |wanted: &RoomChoice| QuoteLine {
            type_id: wanted.type_id.clone(),
            rate_id: wanted.rate_id.clone(),
            arrival: wanted.arrival.clone(),
            departure: wanted.departure.clone(),
            adults: wanted.adults,
            child_ages: wanted.child_ages.clone(),
            quantity: wanted.quantity,
            room_name: "Room".to_owned(),
            rate_name: "Rate".to_owned(),
            inclusions: String::new(),
            total: 0,
            due_now: 0,
            due_at_hotel: 0,
            nights: Vec::new(),
        };
        let rooms = vec![room("deluxe", "flex", 1), room("suite", "saver", 2)];
        let grant = QuoteGrant {
            token: "qt-1.sig".to_owned(),
            quote: Quote {
                property_id: "hotel-1".to_owned(),
                currency: "THB".to_owned(),
                total: 0,
                due_now: 0,
                due_at_hotel: 0,
                lines: rooms.iter().map(|wanted| line(wanted)).collect(),
                policy_text: None,
            },
        };
        assert!(grant_pins(&grant, &rooms));
        assert_eq!(grant_for(&grant, "hotel-1", &rooms[0]), None);
        let mut extra = grant.clone();
        extra.quote.lines.push(line(&rooms[1]));
        assert!(!grant_pins(&extra, &rooms));
        let mut missing = grant.clone();
        missing.quote.lines.pop();
        assert!(!grant_pins(&missing, &rooms));
        let mut drifted = grant.clone();
        drifted.quote.lines[1].quantity = 1;
        assert!(!grant_pins(&drifted, &rooms));
        let mut aged = grant.clone();
        aged.quote.lines[0].child_ages = vec![9];
        assert!(!grant_pins(&aged, &rooms));
        let single = QuoteGrant {
            token: "qt-2.sig".to_owned(),
            quote: Quote {
                property_id: "hotel-1".to_owned(),
                currency: "THB".to_owned(),
                total: 0,
                due_now: 0,
                due_at_hotel: 0,
                lines: vec![line(&rooms[0])],
                policy_text: None,
            },
        };
        assert_eq!(grant_for(&single, "hotel-1", &rooms[0]), Some(&single));
    }

    #[test]
    fn drop_ok_releases_the_cart_after_a_denied_quote() {
        assert!(drop_ok(false, false, false));
        assert!(drop_ok(false, true, true));
        assert!(!drop_ok(false, true, false));
        assert!(!drop_ok(true, true, true));
        assert!(!drop_ok(true, false, false));
    }

    #[test]
    fn booked_for_pins_hotel() {
        let held = Receipt {
            id: "res-1".to_owned(),
            number: "BKG-1".to_owned(),
            version: 1,
            state: "payment_pending".to_owned(),
            hotel_id: "hotel-1".to_owned(),
            hotel_name: "Hotel".to_owned(),
            guest_name: "Ada".to_owned(),
            guest_email: "ada@example.com".to_owned(),
            currency: "THB".to_owned(),
            total: 0,
            payment_state: "pay_at_hotel".to_owned(),
            management_token: "mgmt-1".to_owned(),
            attempt_token: None,
            checkout_url: None,
            expires_at: None,
            refund_state: None,
        };
        assert_eq!(booked_for(&held, "hotel-1"), Some(&held));
        assert_eq!(booked_for(&held, "hotel-2"), None);
    }

    #[test]
    fn scoped_view_rejects_stale_data_and_error() {
        let data = ("scope-1".to_owned(), Ok("hotel-1".to_owned()));
        assert!(matches!(
            scoped_view(Some(&data), "scope-1"),
            View::Ready(value) if value.as_str() == "hotel-1"
        ));
        assert!(matches!(scoped_view(Some(&data), "scope-2"), View::Wait));
        let failure: (String, Result<String, BookingError>) =
            ("scope-1".to_owned(), Err(BookingError::NotFound));
        assert!(matches!(
            scoped_view(Some(&failure), "scope-1"),
            View::Fail(BookingError::NotFound)
        ));
        assert!(matches!(scoped_view(Some(&failure), "scope-2"), View::Wait));
        let missing = ("scope-1".to_owned(), Ok(None::<String>));
        assert!(matches!(
            scoped_view(Some(&missing), "scope-1"),
            View::Ready(None)
        ));
        assert!(matches!(scoped_view(Some(&missing), "scope-2"), View::Wait));
        let absent: Option<&(String, Result<String, BookingError>)> = None;
        assert!(matches!(scoped_view(absent, "scope-1"), View::Wait));
    }

    #[test]
    fn scoped_state_rejects_stale_error_and_keeps_same_scope_retry() {
        let failure: (String, Option<Result<String, BookingError>>) = (
            "scope-1".to_owned(),
            Some(Err(BookingError::Unavailable("down".to_owned()))),
        );
        assert_eq!(scoped_state(Some(&failure), "scope-2"), None);
        let shown = scoped_state(Some(&failure), "scope-1").expect("same scope error");
        assert!(matches!(shown, Err(BookingError::Unavailable(message)) if message == "down"));
        let ready = ("scope-1".to_owned(), Some(Ok("refreshed".to_owned())));
        assert_eq!(scoped_state(Some(&ready), "scope-2"), None);
        assert!(matches!(
            scoped_state(Some(&ready), "scope-1"),
            Some(Ok(value)) if value.starts_with("refresh")
        ));
        let idle = ("scope-1".to_owned(), None::<Result<String, BookingError>>);
        assert_eq!(scoped_state(Some(&idle), "scope-1"), None);
    }

    #[test]
    fn shown_for_pins_attempt_and_hotel() {
        let held = pay_status("attempt-1", "BKG-1", "hotel-1", "payment_pending");
        assert_eq!(
            shown_for(&held, "attempt-1", Some("hotel-1")),
            Some(&held)
        );
        assert_eq!(shown_for(&held, "attempt-1", None), Some(&held));
        assert_eq!(shown_for(&held, "attempt-2", Some("hotel-1")), None);
        assert_eq!(shown_for(&held, "attempt-1", Some("hotel-2")), None);
    }

    #[test]
    fn record_for_pins_hotel_id() {
        let held = HotelRecord {
            hotel: Hotel {
                id: "hotel-1".to_owned(),
                name: "Hotel".to_owned(),
                description: String::new(),
                address: String::new(),
                contact_email: String::new(),
                contact_phone: String::new(),
                currency: "THB".to_owned(),
                check_in: String::new(),
                check_out: String::new(),
                timezone: String::new(),
                images: Vec::new(),
                rooms: Vec::new(),
            },
            offers: Vec::new(),
        };
        assert_eq!(record_for(&held, "hotel-1"), Some(&held));
        assert_eq!(record_for(&held, "hotel-2"), None);
    }

    #[test]
    fn directory_links_pin_each_entry_slug_and_id() {
        let entry = |slug: &str, id: &str| DirectoryEntry {
            slug: slug.to_owned(),
            id: id.to_owned(),
            name: "Hotel".to_owned(),
            description: String::new(),
            address: String::new(),
            images: Vec::new(),
        };
        assert_eq!(
            directory_links(&entry("acme", "h-1")),
            ("/book/acme/h-1".to_owned(), "/book/acme/manage".to_owned())
        );
        assert_eq!(
            directory_links(&entry("globex", "h-1")),
            (
                "/book/globex/h-1".to_owned(),
                "/book/globex/manage".to_owned()
            )
        );
        assert_eq!(
            directory_links(&entry("acme", "h 1")),
            ("/book/acme/h%201".to_owned(), "/book/acme/manage".to_owned())
        );
        assert!(booking_host_allowed(Some("booking")));
        assert!(!booking_host_allowed(Some("pms")));
        assert!(!booking_host_allowed(None));
    }

    #[test]
    fn guest_layout_scope_pins_tenant_brand_and_safe_manage() {
        assert_eq!(guest_slug("acme"), Some("acme".to_owned()));
        assert_eq!(guest_slug("globex"), Some("globex".to_owned()));
        assert_eq!(guest_slug(""), None);
        assert_eq!(guest_brand_href("acme"), "/book/acme");
        assert_eq!(guest_brand_href("globex"), "/book/globex");
        assert_eq!(guest_brand_href(""), "/");
        assert_eq!(guest_brand_href("a b"), "/book/a%20b");
        assert_eq!(
            guest_manage_href("acme"),
            Some("/book/acme/manage".to_owned())
        );
        assert_eq!(
            guest_manage_href("globex"),
            Some("/book/globex/manage".to_owned())
        );
        assert_eq!(guest_manage_href(""), None);
        let manage = guest_manage_href("acme").expect("tenant manage href");
        assert!(!manage.contains('#'));
        assert!(!manage.contains("token"));
        assert_ne!(manage, manage_href("acme", "mgmt-1"));
        assert_eq!(parse_language("th"), "th");
        assert_eq!(language_cookie("th"), language_cookie("th"));
    }

    #[test]
    fn directory_home_entry_supported_scoped_and_denied() {
        let entry = |slug: &str, id: &str| DirectoryEntry {
            slug: slug.to_owned(),
            id: id.to_owned(),
            name: "Hotel".to_owned(),
            description: String::new(),
            address: String::new(),
            images: Vec::new(),
        };
        assert!(directory_supported(&entry("acme", "h-1")));
        assert!(directory_supported(&entry("acme", "h 1")));
        assert!(!directory_supported(&entry("", "h-1")));
        assert!(!directory_supported(&entry(".", "h-1")));
        assert!(!directory_supported(&entry("..", "h-1")));
        assert!(!directory_supported(&entry("acme", "")));
        assert!(!directory_supported(&entry("acme", "  ")));
        assert!(booking_host_allowed(Some("booking")));
        assert!(!booking_host_allowed(Some("pms")));
        assert!(!booking_host_allowed(None));
        let rows = (
            "scope-booking".to_owned(),
            Ok(vec![entry("acme", "h-1")]),
        );
        assert!(matches!(
            scoped_view(Some(&rows), "scope-booking"),
            View::Ready(found) if found.len() == 1
        ));
        assert!(matches!(scoped_view(Some(&rows), "scope-pms"), View::Wait));
        let (hotel_href, manage_href) = directory_links(&entry("acme", "h-1"));
        assert_eq!(hotel_href, "/book/acme/h-1");
        assert_eq!(manage_href, "/book/acme/manage");
    }

}

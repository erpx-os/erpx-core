use std::sync::Arc;

use dioxus::prelude::*;

use erpx_client::wire::escape;

use erpx_client::new_intent_nonce;

use crate::port::{
    BookingError, BookingPort, ChangeKind, ChangeQuote, ChangeReceipt, DocumentEntry, DocumentRow,
    EditRoom, Guest, GuestDocument, HistoryRow, Hotel, HotelRecord, ManageRate, ManagedBooking,
    ManagedRoom,
    PaymentStatus, Purchases, Quote, QuoteGrant, QuoteLine, Receipt, ReserveIn, RoomChoice,
    SearchInput, check_room, uuid_key, validate_guest, validate_recover, validate_search,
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
    }
}

pub fn retryable(error: &BookingError) -> bool {
    matches!(
        error,
        BookingError::Unauthorized | BookingError::Unavailable(_)
    )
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

pub fn nights_total(room: &ManagedRoom) -> i64 {
    room.nights
        .iter()
        .fold(0i64, |sum, night| sum.saturating_add(night.total))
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

pub fn pending_attempt(booking: &ManagedBooking) -> Option<&str> {
    booking
        .pending_change
        .as_ref()
        .map(|pending| pending.attempt_token.as_str())
        .filter(|token| !token.is_empty())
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

pub fn drop_sel(cart: &[Sel], index: usize) -> Vec<Sel> {
    cart.iter()
        .enumerate()
        .filter(|(seen, _)| *seen != index)
        .map(|(_, item)| item.clone())
        .collect()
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

fn hotel_view(record: &HotelRecord) -> Element {
    let hotel = &record.hotel;
    let check = join_bits(&[&hotel.check_in, &hotel.check_out, &hotel.timezone]);
    rsx! {
        div {
            h2 { class: "bk-h2", "{hotel.name}" }
            p { class: "bk-muted", "{hotel.description}" }
            dl { class: "bk-fields",
                div { class: "bk-field", dt { "Address" } dd { "{hotel.address}" } }
                div { class: "bk-field", dt { "Check-in · out" } dd { "{check}" } }
                div { class: "bk-field", dt { "Contact" } dd { "{hotel.contact_email} · {hotel.contact_phone}" } }
            }
            h3 { class: "bk-h3", "Rooms" }
            div { class: "bk-rows",
                for room in &hotel.rooms {
                    div { class: "bk-row-static",
                        div {
                            div { class: "bk-row-title", "{room.type_id}" }
                            div { class: "bk-row-sub", "{room.description}" }
                        }
                    }
                }
            }
        }
    }
}

fn offer_row_view(quote: &Quote) -> Element {
    let row = offer_row(quote);
    rsx! {
        div { class: "bk-row-static",
            div {
                div { class: "bk-row-title", "{row.title}" }
                div { class: "bk-row-sub", "{row.sub}" }
            }
            div { class: "bk-row-amount", "{row.amount}" }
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
                        div { class: "bk-row-static",
                            div { div { class: "bk-row-sub", "{night.date} · Net {money(night.net, &quote.currency)} · Service {money(night.service, &quote.currency)} · Tax {money(night.tax, &quote.currency)}" } }
                            div { class: "bk-row-amount", "{money(night.total, &quote.currency)}" }
                        }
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
        }
    }
}

fn receipt_view(receipt: &Receipt, slug: &str) -> Element {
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
        }
    }
}

fn payment_view(status: &PaymentStatus, slug: &str) -> Element {
    rsx! {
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
    key: String,
    booking_id: String,
    booking_number: String,
    refund: i64,
}

fn drafts_for(booking: &ManagedBooking, selected: &[String]) -> Vec<EditDraft> {
    let mut drafts = Vec::new();
    for room in &booking.rooms {
        if !selected.contains(&room.id) {
            continue;
        }
        let rate = booking
            .editable_rates
            .iter()
            .find(|seen| seen.id == room.rate_id)
            .or_else(|| booking.editable_rates.first());
        drafts.push(EditDraft {
            stay_id: room.id.clone(),
            arrival: room.arrival.clone(),
            departure: room.departure.clone(),
            rate_id: rate.map(|seen| seen.id.clone()).unwrap_or_else(|| room.rate_id.clone()),
            type_id: rate
                .map(|seen| seen.type_id.clone())
                .unwrap_or_else(|| room.type_id.clone()),
        });
    }
    drafts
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
    let mut local_error = use_signal(|| None::<String>);
    let mut quote_intent = use_signal(|| None::<(ChangeKind, Vec<EditRoom>)>);
    let quote_port = port.clone();
    let quote_token = token.clone();
    let quote_res = use_resource(move || {
        let p = quote_port.clone();
        let quote_token = quote_token.clone();
        async move {
            match quote_intent.read().clone() {
                Some((kind, items)) => Some(p.change_quote(&quote_token, kind, &items).await),
                None => None,
            }
        }
    });
    let mut confirm_intent = use_signal(|| None::<ConfirmCall>);
    let mut confirm_pending = use_signal(|| None::<ConfirmCall>);
    let confirm_port = port.clone();
    let confirm_token = token.clone();
    let confirm_res = use_resource(move || {
        let p = confirm_port.clone();
        let confirm_token = confirm_token.clone();
        async move {
            match confirm_intent.read().clone() {
                Some(call) => Some(
                    p.change_confirm(
                        &confirm_token,
                        call.kind,
                        &call.proposal_token,
                        &call.key,
                        &call.booking_id,
                        &call.booking_number,
                    )
                    .await,
                ),
                None => None,
            }
        }
    });
    let mut pending_intent = use_signal(|| None::<String>);
    let pending_port = port.clone();
    let pending_hotel = booking.hotel_id.clone();
    let pending_res = use_resource(move || {
        let p = pending_port.clone();
        let pending_hotel = pending_hotel.clone();
        async move {
            match pending_intent.read().clone() {
                Some(attempt) => Some(p.payment_status(&attempt, Some(&pending_hotel)).await),
                None => None,
            }
        }
    });
    let quote_got = quote_res.read();
    let quote_state: Option<Option<Result<ChangeQuote, BookingError>>> = (*quote_got).clone();
    let confirm_got = confirm_res.read();
    let confirm_state: Option<Option<Result<ChangeReceipt, BookingError>>> = (*confirm_got).clone();
    let proposal: Option<ChangeQuote> = match &quote_state {
        Some(Some(Ok(quoted))) => Some(quoted.clone()),
        _ => None,
    };
    let receipt: Option<ChangeReceipt> = match &confirm_state {
        Some(Some(Ok(done))) => Some(done.clone()),
        _ => None,
    };
    let quote_error: Option<BookingError> = match &quote_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let confirm_error: Option<BookingError> = match &confirm_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let pending_call = confirm_pending.read().clone();
    let pending_got = pending_res.read();
    let pending_state: Option<Option<Result<Option<PaymentStatus>, BookingError>>> =
        (*pending_got).clone();
    let pending_status: Option<PaymentStatus> = match &pending_state {
        Some(Some(Ok(Some(status)))) => Some(status.clone()),
        _ => None,
    };
    let pending_missing = matches!(&pending_state, Some(Some(Ok(None))));
    let pending_error: Option<BookingError> = match &pending_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let pending_waiting = pending_intent.read().is_some() && pending_state.is_none();
    let quote_waiting = quote_intent.read().is_some() && quote_state.is_none();
    let confirm_waiting = confirm_intent.read().is_some() && confirm_state.is_none();
    let busy = quote_waiting || confirm_waiting || pending_waiting;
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
        drafts.set(drafts_for(&booking_for_open, &selected.read()));
        editor.set(Some(ChangeKind::Change));
        quote_intent.set(None);
        local_error.set(None);
        let mut r = quote_res;
        r.restart();
    });
    let booking_for_cancel = booking.clone();
    let on_open_cancel = Callback::new(move |_: ()| {
        drafts.set(drafts_for(&booking_for_cancel, &selected.read()));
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
            let rate = booking_for_review.editable_rates.iter().find(|seen| seen.id == draft.rate_id);
            let (Some(room), Some(rate)) = (room, rate) else {
                local_error.set(Some("Choose a room and rate from the offers.".to_owned()));
                return;
            };
            match edit_of(room, rate, &draft.arrival, &draft.departure) {
                Ok(edit) => items.push(edit),
                Err(error) => {
                    local_error.set(Some(error_line(&error)));
                    return;
                }
            }
        }
        if items.is_empty() {
            local_error.set(Some("Choose a room and rate from the offers.".to_owned()));
            return;
        }
        local_error.set(None);
        quote_intent.set(Some((kind, items)));
        let mut r = quote_res;
        r.restart();
    });
    let proposal_for_confirm = proposal.clone();
    let booking_for_confirm = booking.clone();
    let on_confirm = Callback::new(move |_: ()| {
        let Some(quoted) = proposal_for_confirm.clone() else {
            local_error.set(Some("Review a new proposal.".to_owned()));
            return;
        };
        let call = match confirm_pending.read().clone() {
            Some(existing) => {
                if existing.kind != quoted.kind
                    || existing.proposal_token != quoted.token
                    || existing.booking_id != booking_for_confirm.id
                    || existing.booking_number != booking_for_confirm.number
                {
                    local_error.set(Some(
                        "Recover the original booking action before confirming different changes."
                            .to_owned(),
                    ));
                    return;
                }
                existing
            }
            None => match new_intent_nonce().and_then(|nonce| uuid_key(&nonce)) {
                Some(key) => ConfirmCall {
                    kind: quoted.kind,
                    proposal_token: quoted.token.clone(),
                    key,
                    booking_id: booking_for_confirm.id.clone(),
                    booking_number: booking_for_confirm.number.clone(),
                    refund: quoted.refund,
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
        let Some(call) = confirm_pending.read().clone() else {
            return;
        };
        local_error.set(None);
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
        editor.set(None);
        drafts.set(Vec::new());
        selected.set(Vec::new());
        local_error.set(None);
        let mut a = confirm_res;
        a.restart();
        let mut b = quote_res;
        b.restart();
        let mut c = pending_res;
        c.restart();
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
    let selected_now = selected.read().clone();
    let drafts_now = drafts.read().clone();
    let error_now = local_error.read().clone();
    let can_change = !booking.editable_rates.is_empty()
        && (booking.purchases.new_work || booking.purchases.settle_existing);
    let can_cancel = booking.purchases.settle_existing;
    let blocked = busy || pending_call.is_some() || booking.pending_change.is_some();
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
                    if let Some(status) = &pending_status {
                        dl { class: "bk-fields",
                            div { class: "bk-field", dt { "Booking" } dd { "{status.number}" } }
                            div { class: "bk-field", dt { "Payment" } dd { "{status.state} · {status.payment_state}" } }
                            if let Some(refund) = &status.refund_state {
                                div { class: "bk-field", dt { "Refund" } dd { "{refund}" } }
                            }
                            if let Some(url) = &status.checkout_url {
                                div { class: "bk-field", dt { "Checkout" } dd { a { href: "{url}", "Continue to payment" } } }
                            }
                        }
                        p { class: "bk-muted", "Refresh the booking to see the updated stay." }
                    }
                    if pending_missing {
                        p { "That payment attempt was not found." }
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
                    if let Some(url) = &done.checkout_url {
                        p { "Complete the additional payment to apply your change. Your original booking remains confirmed." }
                        a { class: "bk-btn", href: "{url}", "Continue to additional payment" }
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
                    p { "The result of your original confirmation is uncertain. Recover it before making other changes." }
                    button {
                        class: "bk-btn bk-btn-ghost",
                        disabled: confirm_waiting,
                        onclick: move |_| on_recover_confirm.call(()),
                        "Recover original confirmation"
                    }
                }
            }
            if let Some(message) = &error_now {
                p { class: "bk-error", role: "alert", "{message}" }
            }
            if let Some(error) = &confirm_error {
                div {
                    p { class: "bk-error", role: "alert", "{error_line(error)}" }
                    if matches!(error, BookingError::Invalid(_)) {
                        button {
                            class: "bk-btn bk-btn-ghost",
                            onclick: move |_| on_discard_confirm.call(()),
                            "Discard and start over"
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
            if editor_now.is_none() && receipt.is_none() {
                div { class: "bk-actions",
                    button {
                        class: "bk-btn",
                        disabled: blocked || selected_now.is_empty() || !can_change,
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
                        }
                    }
                    dl { class: "bk-fields",
                        div { class: "bk-field", dt { "Cancellation fee" } dd { "{money(quoted.fee, &booking.currency)}" } }
                        div { class: "bk-field", dt { "Pay at hotel after this change" } dd { "{money(quoted.items.iter().map(|item| item.due_at_hotel).sum::<i64>(), &booking.currency)}" } }
                        div { class: "bk-field", dt { "Additional payment" } dd { "{money(quoted.due_now, &booking.currency)}" } }
                        div { class: "bk-field", dt { "Refund to request" } dd { "{money(quoted.refund, &booking.currency)}" } }
                    }
                    p { class: "bk-muted", "Refunds need independent approval. Cancelled rooms are released immediately." }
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
                            disabled: confirm_waiting || pending_call.is_some(),
                            onclick: move |_| on_confirm.call(()),
                            if confirm_waiting {
                                "Confirming…"
                            } else {
                                "Confirm changes"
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
                            onclick: move |_| on_close_editor.call(()),
                            "Close"
                        }
                        button {
                            class: "bk-btn",
                            disabled: quote_waiting || pending_call.is_some(),
                            onclick: move |_| on_review.call(()),
                            "Review price and terms"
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
                                div { class: "bk-row-sub", "{refund.state} · {refund.reason}" }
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
                div { class: "bk-row-sub", "{document.id}" }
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
                div { class: "bk-field", dt { "Date" } dd { "{document.date}" } }
                div { class: "bk-field", dt { "Amount" } dd { "{money(document.amount, &document.currency)}" } }
                div { class: "bk-field", dt { "Due at issue" } dd { "{money(document.due_at_issue, &document.currency)}" } }
            }
            div { class: "bk-rows",
                for entry in &document.entries {
                    {entry_row_view(entry)}
                }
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

fn entry_row_view(entry: &DocumentEntry) -> Element {
    let row = entry_row(entry);
    rsx! {
        div { class: "bk-row-static",
            div {
                div { class: "bk-row-title", "{row.title}" }
                div { class: "bk-row-sub", "{row.sub}" }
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
    let recover_port = port.clone();
    let recover_res = use_resource(move || {
        let p = recover_port.clone();
        async move {
            match intent.read().clone() {
                Some((want_number, want_email)) => Some(p.recover(&want_number, &want_email).await),
                None => None,
            }
        }
    });
    let got = recover_res.read();
    let state: Option<Option<Result<String, BookingError>>> = (*got).clone();
    let sent_message: Option<String> = match &state {
        Some(Some(Ok(message))) => Some(message.clone()),
        _ => None,
    };
    let send_error: Option<BookingError> = match &state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let sending = intent.read().is_some() && state.is_none();
    let on_send = Callback::new(move |_: ()| {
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
                    p { class: "bk-error", role: "alert", "{error_line(error)}" }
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
) -> Element {
    SelForm(port.0, slug, property_id, cart)
}

#[allow(non_snake_case)]
fn SelForm(
    port: Arc<dyn BookingPort>,
    slug: String,
    property_id: String,
    mut cart: Signal<Vec<Sel>>,
) -> Element {
    let mut guest_name = use_signal(String::new);
    let mut guest_email = use_signal(String::new);
    let mut guest_phone = use_signal(String::new);
    let mut notes = use_signal(String::new);
    let mut agreed = use_signal(|| false);
    let mut local_error = use_signal(|| None::<String>);
    let mut quote_intent = use_signal(|| None::<Vec<RoomChoice>>);
    let quote_port = port.clone();
    let quote_property = property_id.clone();
    let quote_res = use_resource(move || {
        let p = quote_port.clone();
        let quote_property = quote_property.clone();
        async move {
            match quote_intent.read().clone() {
                Some(rooms) => Some(p.quote(&quote_property, &rooms).await),
                None => None,
            }
        }
    });
    let mut reserve_intent = use_signal(|| None::<ReserveCall>);
    let mut reserve_pending = use_signal(|| None::<ReserveCall>);
    let reserve_port = port.clone();
    let reserve_res = use_resource(move || {
        let p = reserve_port.clone();
        async move {
            match reserve_intent.read().clone() {
                Some(call) => Some(p.reserve(&call.input, &call.key).await),
                None => None,
            }
        }
    });
    let quote_got = quote_res.read();
    let quote_state: Option<Option<Result<QuoteGrant, BookingError>>> = (*quote_got).clone();
    let reserve_got = reserve_res.read();
    let reserve_state: Option<Option<Result<Receipt, BookingError>>> = (*reserve_got).clone();
    let quoted: Option<QuoteGrant> = match &quote_state {
        Some(Some(Ok(grant))) => Some(grant.clone()),
        _ => None,
    }
    .filter(|grant| grant.quote.property_id == property_id);
    let receipt: Option<Receipt> = match &reserve_state {
        Some(Some(Ok(done))) => Some(done.clone()),
        _ => None,
    };
    let quote_error: Option<BookingError> = match &quote_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let reserve_error: Option<BookingError> = match &reserve_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let pending = reserve_pending.read().clone();
    let quote_waiting = quote_intent.read().is_some() && quote_state.is_none();
    let reserve_waiting = reserve_intent.read().is_some() && reserve_state.is_none();
    let busy = quote_waiting || reserve_waiting;
    let locked = pending.is_some() || busy;
    let on_review = Callback::new(move |_: ()| {
        if reserve_pending.read().is_some() {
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
        if !*agreed.read() {
            local_error.set(Some(
                "Review the dates, full price and cancellation terms first.".to_owned(),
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
            Some(existing) => {
                if existing.input != want {
                    local_error.set(Some(
                        "Recover the original reservation first. Your newer details are retained."
                            .to_owned(),
                    ));
                    return;
                }
                existing
            }
            None => match new_intent_nonce().and_then(|nonce| uuid_key(&nonce)) {
                Some(key) => ReserveCall { input: want, key },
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
        reserve_intent.set(Some(call));
        let mut r = reserve_res;
        r.restart();
    });
    let on_recover = Callback::new(move |_: ()| {
        let Some(call) = reserve_pending.read().clone() else {
            return;
        };
        local_error.set(None);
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
    let on_new = Callback::new(move |_: ()| {
        reserve_pending.set(None);
        reserve_intent.set(None);
        quote_intent.set(None);
        agreed.set(false);
        local_error.set(None);
        cart.set(Vec::new());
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
                {receipt_view(receipt_now, &slug)}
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
                                        if reserve_pending.read().is_some() || quote_intent.read().is_some() {
                                            return;
                                        }
                                        let next = drop_sel(&cart.read(), index);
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
                        p { "The result of your original reservation is uncertain. Recover it before starting another request. Your newer details are retained." }
                        button {
                            class: "bk-btn bk-btn-ghost",
                            disabled: reserve_waiting,
                            onclick: move |_| on_recover.call(()),
                            "Recover original reservation"
                        }
                    }
                }
                if let Some(message) = &error_now {
                    p { class: "bk-error", role: "alert", "{message}" }
                }
                if let Some(error) = &reserve_error {
                    div {
                        p { class: "bk-error", role: "alert", "{error_line(error)}" }
                        if matches!(error, BookingError::Invalid(_)) {
                            button {
                                class: "bk-btn bk-btn-ghost",
                                onclick: move |_| on_discard.call(()),
                                "Discard and start over"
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
}

#[component]
fn OfferPanel(
    port: BookPort,
    slug: String,
    property_id: String,
    offer: Quote,
    cart: Signal<Vec<Sel>>,
) -> Element {
    OfferForm(port.0, slug, property_id, offer, cart)
}

#[allow(non_snake_case)]
fn OfferForm(
    port: Arc<dyn BookingPort>,
    slug: String,
    property_id: String,
    offer: Quote,
    mut cart: Signal<Vec<Sel>>,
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
    let quote_port = port.clone();
    let quote_property = property_id.clone();
    let quote_res = use_resource(move || {
        let p = quote_port.clone();
        let quote_property = quote_property.clone();
        async move {
            match quote_intent.read().clone() {
                Some(room) => Some(p.quote(&quote_property, &[room]).await),
                None => None,
            }
        }
    });
    let mut reserve_intent = use_signal(|| None::<ReserveCall>);
    let mut reserve_pending = use_signal(|| None::<ReserveCall>);
    let reserve_port = port.clone();
    let reserve_res = use_resource(move || {
        let p = reserve_port.clone();
        async move {
            match reserve_intent.read().clone() {
                Some(call) => Some(p.reserve(&call.input, &call.key).await),
                None => None,
            }
        }
    });
    let quote_got = quote_res.read();
    let quote_state: Option<Option<Result<QuoteGrant, BookingError>>> = (*quote_got).clone();
    let reserve_got = reserve_res.read();
    let reserve_state: Option<Option<Result<Receipt, BookingError>>> = (*reserve_got).clone();
    let quoted: Option<QuoteGrant> = match &quote_state {
        Some(Some(Ok(grant))) => Some(grant.clone()),
        _ => None,
    };
    let receipt: Option<Receipt> = match &reserve_state {
        Some(Some(Ok(receipt))) => Some(receipt.clone()),
        _ => None,
    };
    let quote_error: Option<BookingError> = match &quote_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let reserve_error: Option<BookingError> = match &reserve_state {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let pending = reserve_pending.read().clone();
    let quote_waiting = quote_intent.read().is_some() && quote_state.is_none();
    let reserve_waiting = reserve_intent.read().is_some() && reserve_state.is_none();
    let busy = quote_waiting || reserve_waiting;
    let locked = pending.is_some() || busy;
    let line_for_review = line.clone();
    let on_review = Callback::new(move |_: ()| {
        if reserve_pending.read().is_some() {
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
        if !*agreed.read() {
            local_error.set(Some("Review the dates, full price and cancellation terms first.".to_owned()));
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
            Some(existing) => {
                if existing.input != want {
                    local_error.set(Some("Recover the original reservation first. Your newer details are retained.".to_owned()));
                    return;
                }
                existing
            }
            None => match new_intent_nonce().and_then(|nonce| uuid_key(&nonce)) {
                Some(key) => ReserveCall { input: want, key },
                None => {
                    local_error.set(Some("Secure request key is unavailable. Reload the page, then try again.".to_owned()));
                    return;
                }
            },
        };
        local_error.set(None);
        reserve_pending.set(Some(call.clone()));
        reserve_intent.set(Some(call));
        let mut r = reserve_res;
        r.restart();
    });
    let on_recover = Callback::new(move |_: ()| {
        let Some(call) = reserve_pending.read().clone() else {
            return;
        };
        local_error.set(None);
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
    let on_new = Callback::new(move |_: ()| {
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
    let line_for_add = line.clone();
    let on_add_sel = Callback::new(move |_: ()| {
        if reserve_pending.read().is_some() {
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
                match add_sel(&current, item) {
                    Ok(next) => {
                        cart.set(next);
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
            if let Some(receipt_now) = &receipt {
                {receipt_view(receipt_now, &slug)}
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
                        p { "The result of your original reservation is uncertain. Recover it before starting another request. Your newer details are retained." }
                        button {
                            class: "bk-btn bk-btn-ghost",
                            disabled: reserve_waiting,
                            onclick: move |_| on_recover.call(()),
                            "Recover original reservation"
                        }
                    }
                }
                if let Some(message) = &error_now {
                    p { class: "bk-error", role: "alert", "{message}" }
                }
                if let Some(error) = &reserve_error {
                    div {
                        p { class: "bk-error", role: "alert", "{error_line(error)}" }
                        if matches!(error, BookingError::Invalid(_)) {
                            button {
                                class: "bk-btn bk-btn-ghost",
                                onclick: move |_| on_discard.call(()),
                                "Discard and start over"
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
                            class: "bk-btn bk-btn-ghost",
                            disabled: busy || pending.is_some(),
                            onclick: move |_| on_add_sel.call(()),
                            "Add room to selection"
                        }
                        button {
                            class: "bk-btn",
                            disabled: busy || pending.is_some(),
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
    let first = port.clone();
    let want = property_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        let search = search.clone();
        async move { p.get_hotel(&search, &want).await }
    });
    let got = record.read();
    let cart = use_signal(Vec::<Sel>::new);
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "bk-root",
            style { "{CSS}" }
            {head("Hotel", &holding_slug)}
            section { class: "bk-card", aria_label: "Hotel record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(record)) => rsx! {
                        {hotel_view(record)}
                        h3 { class: "bk-h3", "Offers" }
                        if record.offers.is_empty() {
                            p { class: "bk-muted", "No offers for these dates." }
                        } else {
                            for quote in record.offers.iter() {
                                OfferPanel { key: "{offer_key(quote)}", port: BookPort(port.clone()), slug: holding_slug.clone(), property_id: property_id.clone(), offer: quote.clone(), cart: cart }
                            }
                        }
                        SelPanel { port: BookPort(port.clone()), slug: holding_slug.clone(), property_id: property_id.clone(), cart: cart }
                    },
                    View::Ready(None) => not_found("Hotel not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HotelList(port: Arc<dyn BookingPort>, holding_slug: String, search: SearchInput) -> Element {
    let first = port.clone();
    let catalog = use_resource(move || {
        let p = first.clone();
        async move { p.catalog().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut cart = use_signal(Vec::<Sel>::new);
    let mut applied = use_signal(|| search.clone());
    let mut arrival = use_signal(|| search.arrival.clone());
    let mut departure = use_signal(|| search.departure.clone());
    let mut adults = use_signal(|| search.adults.to_string());
    let mut children = use_signal(|| {
        search
            .child_ages
            .iter()
            .map(|age| age.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    });
    let mut quantity = use_signal(|| search.quantity.to_string());
    let mut search_error = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let wanted = applied.read().clone();
            match picked.read().clone() {
                Some(id) => p.get_hotel(&wanted, &id).await,
                None => Ok(None),
            }
        }
    });
    let got = catalog.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(hotels) => (hotel_rows(hotels), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut c = catalog;
        c.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let apply = Callback::new(move |_: ()| {
        match search_of(
            &arrival.read(),
            &departure.read(),
            &adults.read(),
            &children.read(),
            &quantity.read(),
        ) {
            Ok(input) => {
                applied.set(input);
                search_error.set(None);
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
    rsx! {
        div { class: "bk-root",
            style { "{CSS}" }
            {head("Hotels", &holding_slug)}
            section { class: "bk-card", aria_label: "Search availability",
                div { class: "bk-form",
                    div {
                        label { class: "bk-label", r#for: "bk-arrival", "Check-in" }
                        input {
                            id: "bk-arrival",
                            class: "bk-input",
                            r#type: "date",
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
                    onclick: move |_| apply.call(()),
                    "Search availability"
                }
            }
            section { class: "bk-card", aria_label: "Hotels",
                if waiting {
                    p { class: "bk-muted", role: "status", "Loading…" }
                } else if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                } else if rows.is_empty() {
                    p { class: "bk-muted", "Online reservations are not open yet." }
                } else {
                    div { class: "bk-rows",
                        for row in rows.iter().cloned() {
                            button {
                                class: if want.as_deref() == Some(row.id.as_str()) { "bk-row bk-row-active" } else { "bk-row" },
                                aria_pressed: if want.as_deref() == Some(row.id.as_str()) { "true" } else { "false" },
                                onclick: move |_| {
                                    let next_id = row.id.clone();
                                    if picked.read().as_deref() != Some(next_id.as_str()) {
                                        cart.set(Vec::new());
                                    }
                                    picked.set(Some(next_id));
                                },
                                div {
                                    div { class: "bk-row-title", "{row.title}" }
                                    div { class: "bk-row-sub", "{row.sub}" }
                                }
                            }
                        }
                    }
                }
            }
            if want.is_some() {
                section { class: "bk-card", aria_label: "Hotel record",
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(record)) => rsx! {
                            {hotel_view(record)}
                            h3 { class: "bk-h3", "Offers" }
                            if record.offers.is_empty() {
                                p { class: "bk-muted", "No offers for these dates." }
                            } else {
                                for quote in record.offers.iter() {
                                    OfferPanel { key: "{offer_key(quote)}", port: BookPort(port.clone()), slug: holding_slug.clone(), property_id: record.hotel.id.clone(), offer: quote.clone(), cart: cart }
                                }
                            }
                            SelPanel { port: BookPort(port.clone()), slug: holding_slug.clone(), property_id: record.hotel.id.clone(), cart: cart }
                        },
                        View::Ready(None) => not_found("Hotel not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PaymentRecord(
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
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "bk-root",
            style { "{CSS}" }
            {head("Booking payment", &holding_slug)}
            section { class: "bk-card", aria_label: "Booking payment",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(status)) => payment_view(status, &holding_slug),
                    View::Ready(None) => not_found("Booking payment not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ManageRecord(port: Arc<dyn BookingPort>, holding_slug: String, token: String) -> Element {
    let first = port.clone();
    let want = token.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.manage(&want).await }
    });
    let mut opened = use_signal(|| None::<String>);
    let second = port.clone();
    let doc_token = token.clone();
    let document = use_resource(move || {
        let p = second.clone();
        let doc_token = doc_token.clone();
        async move {
            match opened.read().clone() {
                Some(id) => p.document(&doc_token, &id).await,
                None => Ok(None),
            }
        }
    });
    let got = record.read();
    let got_document = document.read();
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
    rsx! {
        div { class: "bk-root",
            style { "{CSS}" }
            {head("Your stay", &holding_slug)}
            section { class: "bk-card", aria_label: "Your booking",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                    View::Fail(error) => rsx! {
                        {fail_block(error, retry)}
                        RecoverPanel { port: BookPort(port.clone()) }
                    },
                    View::Ready(booking) => rsx! {
                        ManagePanel { port: BookPort(port.clone()), token: token.clone(), booking: booking.clone(), refresh: refresh, open_doc: open_doc }
                        RecoverPanel { port: BookPort(port.clone()) }
                    },
                }
            }
            if want_document.is_some() {
                section { class: "bk-card", aria_label: "Booking document",
                    match view((*got_document).as_ref()) {
                        View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_document),
                        View::Ready(Some(document)) => document_view(document),
                        View::Ready(None) => not_found("Document not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DocumentRecord(
    port: Arc<dyn BookingPort>,
    holding_slug: String,
    token: String,
    document_id: String,
) -> Element {
    let first = port.clone();
    let want_token = token.clone();
    let want_doc = document_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want_token = want_token.clone();
        let want_doc = want_doc.clone();
        async move { p.document(&want_token, &want_doc).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "bk-root",
            style { "{CSS}" }
            {head("Booking document", &holding_slug)}
            section { class: "bk-card", aria_label: "Booking document",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "bk-muted", role: "status", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(document)) => document_view(document),
                    View::Ready(None) => not_found("Document not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RecoverRecord(port: Arc<dyn BookingPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "bk-root",
            style { "{CSS}" }
            {head("Find your booking", &holding_slug)}
            section { class: "bk-card", aria_label: "Find your booking",
                RecoverPanel { port: BookPort(port) }
            }
        }
    }
}

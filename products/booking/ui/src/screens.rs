use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    BookingError, BookingPort, DocumentEntry, GuestDocument, Hotel, HotelRecord, ManagedBooking,
    ManagedRoom, PaymentStatus, Quote, SearchInput,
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

fn hotel_record_view(record: &HotelRecord) -> Element {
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
            h3 { class: "bk-h3", "Offers" }
            if record.offers.is_empty() {
                p { class: "bk-muted", "No offers for these dates." }
            } else {
                div { class: "bk-rows",
                    for quote in &record.offers {
                        {offer_row_view(quote)}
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

fn payment_view(status: &PaymentStatus) -> Element {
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
        }
    }
}

fn managed_view(booking: &ManagedBooking) -> Element {
    rsx! {
        div {
            h2 { class: "bk-h2", "{booking.number} · {booking.hotel_name}" }
            p { class: "bk-muted", "{join_bits(&[&booking.state, &booking.payment_state])}" }
            dl { class: "bk-fields",
                div { class: "bk-field", dt { "Guest" } dd { "{booking.guest_name}" } }
                div { class: "bk-field", dt { "Total" } dd { "{money(booking.total, &booking.currency)}" } }
                div { class: "bk-field", dt { "Due at hotel" } dd { "{money(booking.due_at_hotel, &booking.currency)}" } }
            }
            h3 { class: "bk-h3", "Rooms" }
            div { class: "bk-rows",
                for room in &booking.rooms {
                    {room_row_view(room)}
                }
            }
            h3 { class: "bk-h3", "Documents" }
            if booking.documents.is_empty() {
                p { class: "bk-muted", "No documents yet." }
            } else {
                div { class: "bk-rows",
                    for document in &booking.documents {
                        div { class: "bk-row-static",
                            div {
                                div { class: "bk-row-title", "{document.kind}" }
                                div { class: "bk-row-sub", "{document.id}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn room_row_view(room: &ManagedRoom) -> Element {
    let row = room_row(room);
    rsx! {
        div { class: "bk-row-static",
            div {
                div { class: "bk-row-title", "{row.title}" }
                div { class: "bk-row-sub", "{row.sub}" }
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
                    View::Wait => rsx! { p { class: "bk-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(record)) => hotel_record_view(record),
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
    let second = port.clone();
    let record_search = search.clone();
    let record = use_resource(move || {
        let p = second.clone();
        let search = record_search.clone();
        async move {
            match picked.read().clone() {
                Some(id) => p.get_hotel(&search, &id).await,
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
    rsx! {
        div { class: "bk-root",
            style { "{CSS}" }
            {head("Hotels", &holding_slug)}
            section { class: "bk-card", aria_label: "Hotels",
                if waiting {
                    p { class: "bk-muted", "Loading…" }
                } else if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                } else if rows.is_empty() {
                    p { class: "bk-muted", "Online reservations are not open yet." }
                } else {
                    div { class: "bk-rows",
                        for row in rows.iter().cloned() {
                            button {
                                class: if want.as_deref() == Some(row.id.as_str()) { "bk-row bk-row-active" } else { "bk-row" },
                                onclick: move |_| picked.set(Some(row.id.clone())),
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
                        View::Wait => rsx! { p { class: "bk-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(record)) => hotel_record_view(record),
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
                    View::Wait => rsx! { p { class: "bk-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(status)) => payment_view(status),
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
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "bk-root",
            style { "{CSS}" }
            {head("Your stay", &holding_slug)}
            section { class: "bk-card", aria_label: "Your booking",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "bk-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(booking) => managed_view(booking),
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
                    View::Wait => rsx! { p { class: "bk-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(document)) => document_view(document),
                    View::Ready(None) => not_found("Document not found"),
                }
            }
        }
    }
}

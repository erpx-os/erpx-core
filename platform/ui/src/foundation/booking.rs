use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::stored_company_selector;
use super::{blocked_transport, client_transport, held_context, with_selector_header};

#[derive(Clone)]
pub(super) struct BookPort(pub(super) Arc<dyn erpx_booking_product_ui::BookingPort>);

impl PartialEq for BookPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_booking_port(held: Option<erpx_client::Context>) -> BookPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    let slug = if slug.is_empty() {
        "holding".to_owned()
    } else {
        slug
    };
    let origin = if erpx_booking_product_ui::valid_origin(&anchor) {
        anchor.clone()
    } else if erpx_booking_product_ui::valid_origin(&base) {
        base.clone()
    } else {
        "https://localhost".to_owned()
    };
    let base = if base.is_empty() { origin.clone() } else { base };
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    match erpx_booking_product_ui::HttpBookingPort::new(base, slug, origin, headers, transport) {
        Ok(http) => BookPort(Arc::new(http)),
        Err(_) => BookPort(Arc::new(
            erpx_booking_product_ui::HttpBookingPort::new(
                "https://localhost".to_owned(),
                "holding".to_owned(),
                "https://localhost".to_owned(),
                Vec::new(),
                blocked_transport("booking unavailable".to_owned()),
            )
            .expect("booking fallback port"),
        )),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BookingScreen {
    Hotels,
    Hotel,
    Payment,
    Manage,
    Document,
    Recover,
}

pub(super) fn booking_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()
        && id.chars().count() <= 128
        && !id.chars().any(|ch| ch.is_whitespace() || ch.is_control()))
    .then(|| id.to_owned())
}

pub(super) fn booking_token(text: &str) -> Option<String> {
    let token = text.trim();
    (!token.is_empty()
        && token.encode_utf16().count() <= 200
        && !token.chars().any(|ch| ch.is_whitespace() || ch.is_control()))
    .then(|| token.to_owned())
}

#[cfg(test)]
#[test]
fn booking_id_trims_and_rejects_empty() {
    assert_eq!(booking_id("  hotel-1  "), Some("hotel-1".to_owned()));
    assert_eq!(booking_id(""), None);
    assert_eq!(booking_id("   "), None);
    assert_eq!(booking_id("a b"), None);
    assert_eq!(booking_id(&"x".repeat(129)), None);
    assert_eq!(booking_id(&"x".repeat(128)), Some("x".repeat(128)));
}

#[cfg(test)]
#[test]
fn booking_token_trims_and_bounds_length() {
    assert_eq!(booking_token("  tok-1.sig  "), Some("tok-1.sig".to_owned()));
    assert_eq!(booking_token(""), None);
    assert_eq!(booking_token("   "), None);
    assert_eq!(booking_token("a b"), None);
    assert_eq!(booking_token(&"x".repeat(201)), None);
    assert_eq!(booking_token(&"x".repeat(200)), Some("x".repeat(200)));
}

pub(super) fn booking_search() -> erpx_booking_product_ui::SearchInput {
    erpx_booking_product_ui::SearchInput {
        arrival: String::new(),
        departure: String::new(),
        adults: 1,
        child_ages: Vec::new(),
        quantity: 1,
    }
}

#[component]
pub(super) fn BokHotelListView(port: BookPort, slug: String) -> Element {
    erpx_booking_product_ui::HotelList(port.0, slug, booking_search())
}

#[component]
pub(super) fn BokHotelRecordScreenView(port: BookPort, slug: String, id: String) -> Element {
    erpx_booking_product_ui::HotelRecordScreen(port.0, slug, id, booking_search())
}

#[component]
pub(super) fn BokPaymentRecordView(port: BookPort, slug: String, id: String, property: Option<String>) -> Element {
    erpx_booking_product_ui::PaymentRecord(port.0, slug, id, property)
}

#[component]
pub(super) fn BokManageRecordView(port: BookPort, slug: String, id: String) -> Element {
    erpx_booking_product_ui::ManageRecord(port.0, slug, id)
}

#[component]
pub(super) fn BokDocumentRecordView(port: BookPort, slug: String, manage: String, id: String) -> Element {
    erpx_booking_product_ui::DocumentRecord(port.0, slug, manage, id)
}

#[component]
pub(super) fn BokRecoverRecordView(port: BookPort, slug: String) -> Element {
    erpx_booking_product_ui::RecoverRecord(port.0, slug)
}

#[component]
pub(super) fn BookingPanel(port: BookPort, slug: String) -> Element {
    let port = port.0.clone();
    let mut screen = use_signal(|| BookingScreen::Hotels);
    let mut hotel_text = use_signal(String::new);
    let mut hotel_pick = use_signal(|| None::<String>);
    let mut attempt_text = use_signal(String::new);
    let mut attempt_pick = use_signal(|| None::<String>);
    let mut property_text = use_signal(String::new);
    let mut property_pick = use_signal(|| None::<String>);
    let mut token_text = use_signal(String::new);
    let mut token_pick = use_signal(|| None::<String>);
    let mut doc_token_text = use_signal(String::new);
    let mut doc_token_pick = use_signal(|| None::<String>);
    let mut doc_text = use_signal(String::new);
    let mut doc_pick = use_signal(|| None::<String>);
    let now = *screen.read();
    let hotel_value = hotel_text.read().clone();
    let attempt_value = attempt_text.read().clone();
    let property_value = property_text.read().clone();
    let token_value = token_text.read().clone();
    let doc_token_value = doc_token_text.read().clone();
    let doc_value = doc_text.read().clone();
    let hotel = hotel_pick.read().clone();
    let attempt = attempt_pick.read().clone();
    let property = property_pick.read().clone();
    let token = token_pick.read().clone();
    let doc_token = doc_token_pick.read().clone();
    let doc = doc_pick.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Booking",
            nav { class: "fx-tiles", aria_label: "Booking screens",
                button {
                    class: if now == BookingScreen::Hotels { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Hotels { "true" } else { "false" },
                    aria_label: "Open hotels",
                    onclick: move |_| screen.set(BookingScreen::Hotels),
                    span { class: "fx-tile-label", "Hotels" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == BookingScreen::Hotel { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Hotel { "true" } else { "false" },
                    aria_label: "Open hotel record",
                    onclick: move |_| screen.set(BookingScreen::Hotel),
                    span { class: "fx-tile-label", "Hotel record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == BookingScreen::Payment { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Payment { "true" } else { "false" },
                    aria_label: "Open payment",
                    onclick: move |_| screen.set(BookingScreen::Payment),
                    span { class: "fx-tile-label", "Payment" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == BookingScreen::Manage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Manage { "true" } else { "false" },
                    aria_label: "Open manage booking",
                    onclick: move |_| screen.set(BookingScreen::Manage),
                    span { class: "fx-tile-label", "Manage booking" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == BookingScreen::Document { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Document { "true" } else { "false" },
                    aria_label: "Open booking document",
                    onclick: move |_| screen.set(BookingScreen::Document),
                    span { class: "fx-tile-label", "Booking document" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == BookingScreen::Recover { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Recover { "true" } else { "false" },
                    aria_label: "Open find booking",
                    onclick: move |_| screen.set(BookingScreen::Recover),
                    span { class: "fx-tile-label", "Find booking" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                BookingScreen::Hotels => rsx! {
                    BokHotelListView { port: BookPort(port.clone()), slug: slug.clone() }
                },
                BookingScreen::Hotel => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{hotel_value}",
                            placeholder: "Hotel ID",
                            aria_label: "Hotel ID",
                            oninput: move |evt| hotel_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: booking_id(&hotel_value).is_none(),
                            onclick: move |_| hotel_pick.set(booking_id(&hotel_text.read())),
                            "Open hotel"
                        }
                    }
                    if let Some(id) = &hotel {
                        div { key: "bk-hotel-{id}",
                            BokHotelRecordScreenView { port: BookPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a hotel ID to open the hotel." }
                    }
                },
                BookingScreen::Payment => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{attempt_value}",
                            placeholder: "Payment attempt token",
                            aria_label: "Payment attempt token",
                            oninput: move |evt| attempt_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{property_value}",
                            placeholder: "Hotel ID (optional)",
                            aria_label: "Hotel ID (optional)",
                            oninput: move |evt| property_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: booking_token(&attempt_value).is_none(),
                            onclick: move |_| {
                                attempt_pick.set(booking_token(&attempt_text.read()));
                                property_pick.set(booking_id(&property_text.read()));
                            },
                            "Open payment"
                        }
                    }
                    if let Some(id) = &attempt {
                        div { key: "bk-payment-{id}",
                            BokPaymentRecordView { port: BookPort(port.clone()), slug: slug.clone(), id: id.clone(), property: property.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a payment attempt token to open the payment." }
                    }
                },
                BookingScreen::Manage => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{token_value}",
                            placeholder: "Management token",
                            aria_label: "Management token",
                            oninput: move |evt| token_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: booking_token(&token_value).is_none(),
                            onclick: move |_| token_pick.set(booking_token(&token_text.read())),
                            "Open booking"
                        }
                    }
                    if let Some(id) = &token {
                        div { key: "bk-manage-{id}",
                            BokManageRecordView { port: BookPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a management token to open the booking." }
                    }
                },
                BookingScreen::Document => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{doc_token_value}",
                            placeholder: "Management token",
                            aria_label: "Management token",
                            oninput: move |evt| doc_token_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{doc_value}",
                            placeholder: "Document ID",
                            aria_label: "Document ID",
                            oninput: move |evt| doc_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: booking_token(&doc_token_value).is_none() || booking_id(&doc_value).is_none(),
                            onclick: move |_| {
                                doc_token_pick.set(booking_token(&doc_token_text.read()));
                                doc_pick.set(booking_id(&doc_text.read()));
                            },
                            "Open document"
                        }
                    }
                    if let (Some(manage), Some(id)) = (&doc_token, &doc) {
                        div { key: "bk-document-{id}",
                            BokDocumentRecordView { port: BookPort(port.clone()), slug: slug.clone(), manage: manage.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a management token and document ID to open the document." }
                    }
                },
                BookingScreen::Recover => rsx! {
                    BokRecoverRecordView { port: BookPort(port.clone()), slug: slug.clone() }
                },
            }
        }
    }
}

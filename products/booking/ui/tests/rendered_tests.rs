use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_booking_product_ui::port::{
    BookingError, BookingPort, ChangeItem, ChangeKind, ChangeQuote, ChangeReceipt, DirectoryEntry,
    DocumentEntry, DocumentRow, EditRoom, Fut, GuestDocument, HistoryRow, Hotel, HotelImage,
    HotelRecord as HotelRecordData, ManageRate, ManagedBooking, ManagedRoom, Night, PaymentStatus,
    PendingChange, Purchases, Quote, QuoteGrant, QuoteLine, Receipt, RefundRow, ReserveIn,
    RoomChoice,
    RoomContent, SearchInput, RECOVERY_MESSAGE,
};
use erpx_booking_product_ui::screens::{
    DirectoryRecord, DocumentRecord, HotelList, HotelRecord, ManageRecord, PaymentRecord,
    RecoverRecord, guest_layout,
};

#[derive(Clone)]
struct Port(Arc<dyn BookingPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    slug: String,
    id: String,
    product: Option<String>,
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

fn list_root(props: RootProps) -> Element {
    HotelList(props.port.0, props.slug, search())
}

fn record_root(props: RootProps) -> Element {
    HotelRecord(props.port.0, props.slug, props.id, search())
}

fn payment_root(props: RootProps) -> Element {
    PaymentRecord(props.port.0, props.slug, "pay-1.sig".to_owned(), Some(props.id))
}

fn manage_root(props: RootProps) -> Element {
    ManageRecord(props.port.0, props.slug, props.id)
}

fn document_root(props: RootProps) -> Element {
    DocumentRecord(props.port.0, props.slug, "mgmt-1".to_owned(), props.id)
}

fn recover_root(props: RootProps) -> Element {
    RecoverRecord(props.port.0, props.slug)
}

fn directory_root(props: RootProps) -> Element {
    DirectoryRecord(props.port.0, props.product)
}

fn guest_shell_root(props: RootProps) -> Element {
    let language = use_signal(|| "en".to_owned());
    let theme = use_signal(|| "system".to_owned());
    guest_layout(
        Some(props.slug.clone()),
        language,
        theme,
        rsx! {
            p { "Public hotel" }
        },
    )
}

#[derive(Default)]
struct Rendered {
    texts: Vec<String>,
    tags: Vec<String>,
}

impl Rendered {
    fn has(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text.contains(needle))
    }

    fn short_texts(&self) -> Vec<&str> {
        self.texts
            .iter()
            .map(String::as_str)
            .filter(|text| text.len() <= 160)
            .collect()
    }
}

fn collect(out: &mut Rendered, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.texts.push(value.clone());
            }
            Mutation::CreateElement { tag, .. } => out.tags.push(tag.clone()),
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.texts.push(value.clone()),
            _ => {}
        }
    }
}

fn render<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Rendered {
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut out = Rendered::default();
    collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

fn assert_has(rendered: &Rendered, needle: &str) {
    assert!(
        rendered.has(needle),
        "missing {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn assert_lacks(rendered: &Rendered, needle: &str) {
    assert!(
        !rendered.has(needle),
        "unexpected {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        port: Port(Arc::new(fake)),
        slug: "acme".to_owned(),
        id: id.to_owned(),
        product: Some("booking".to_owned()),
    }
}

fn sample_hotel(id: &str) -> Hotel {
    Hotel {
        id: id.to_owned(),
        name: "Hotel One".to_owned(),
        description: "Sea view stay".to_owned(),
        address: "1 Beach Road".to_owned(),
        contact_email: "stay@hotel.example".to_owned(),
        contact_phone: "+66 2 000 0000".to_owned(),
        currency: "THB".to_owned(),
        check_in: "14:00".to_owned(),
        check_out: "12:00".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        images: vec![HotelImage {
            publication_id: "img-1".to_owned(),
            alt: "Front".to_owned(),
        }],
        rooms: vec![RoomContent {
            type_id: "deluxe".to_owned(),
            description: "Sea view".to_owned(),
            beds: "King bed".to_owned(),
            size_sqm: Some(32),
            amenities: "Sea-view balcony".to_owned(),
            images: vec![HotelImage {
                publication_id: "room-1".to_owned(),
                alt: "Deluxe room".to_owned(),
            }],
        }],
    }
}

fn sample_quote() -> Quote {
    Quote {
        property_id: "hotel-1".to_owned(),
        currency: "THB".to_owned(),
        total: 300000,
        due_now: 300000,
        due_at_hotel: 0,
        policy_text: Some("Free cancellation".to_owned()),
        lines: vec![QuoteLine {
            type_id: "deluxe".to_owned(),
            rate_id: "flex".to_owned(),
            arrival: "2026-11-01".to_owned(),
            departure: "2026-11-03".to_owned(),
            adults: 2,
            child_ages: vec![7],
            quantity: 1,
            room_name: "Deluxe Sea View".to_owned(),
            rate_name: "Flexible".to_owned(),
            inclusions: "Breakfast".to_owned(),
            total: 300000,
            due_now: 300000,
            due_at_hotel: 0,
            nights: vec![Night {
                date: "2026-11-01".to_owned(),
                net: 250000,
                service: 15000,
                tax: 35000,
                total: 300000,
            }],
        }],
    }
}

#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    waker: Mutex<Option<Waker>>,
}

impl Gate {
    fn shut(&self) {
        *self.open.lock().expect("gate lock") = false;
    }

    fn open(&self) {
        *self.open.lock().expect("gate lock") = true;
        if let Some(wake) = self.waker.lock().expect("gate lock").take() {
            wake.wake();
        }
    }
}

struct GateWait {
    gate: Arc<Gate>,
}

impl Future for GateWait {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if *self.gate.open.lock().expect("gate lock") {
            return Poll::Ready(());
        }
        *self.gate.waker.lock().expect("gate lock") = Some(cx.waker().clone());
        if *self.gate.open.lock().expect("gate lock") {
            return Poll::Ready(());
        }
        Poll::Pending
    }
}

#[derive(Clone)]
struct Fake {
    stale: bool,
    probe: Arc<Mutex<Vec<&'static str>>>,
    recover_calls: Arc<AtomicUsize>,
    recover_gate: Option<Arc<Gate>>,
    catalog_gate: Option<Arc<Gate>>,
    hotels: Vec<Hotel>,
    directory: Vec<DirectoryEntry>,
    record: HotelRecordData,
    payment: PaymentStatus,
    managed: ManagedBooking,
    document: GuestDocument,
    fail: Option<BookingError>,
    catalog_fail: Option<BookingError>,
    confirm_fail: Option<BookingError>,
    cancel_fail: Option<BookingError>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            stale: false,
            probe: Arc::default(),
            recover_calls: Arc::default(),
            recover_gate: None,
            catalog_gate: None,
            hotels: vec![sample_hotel("hotel-1"), sample_hotel("hotel-2")],
            directory: vec![
                DirectoryEntry {
                    slug: "acme".to_owned(),
                    id: "h-1".to_owned(),
                    name: "Acme Directory Hotel".to_owned(),
                    description: "Acme sea view".to_owned(),
                    address: "1 Acme Road".to_owned(),
                    images: vec![],
                },
                DirectoryEntry {
                    slug: "globex".to_owned(),
                    id: "h-1".to_owned(),
                    name: "Globex Directory Hotel".to_owned(),
                    description: "Globex hill view".to_owned(),
                    address: "2 Globex Road".to_owned(),
                    images: vec![],
                },
            ],
            record: HotelRecordData {
                hotel: sample_hotel("hotel-1"),
                offers: vec![sample_quote()],
            },
            payment: PaymentStatus {
                number: "BKG-1".to_owned(),
                state: "paid".to_owned(),
                payment_state: "received".to_owned(),
                hotel_id: "hotel-1".to_owned(),
                hotel_name: "Hotel One".to_owned(),
                checkout_url: None,
                management_token: Some("mgmt-1".to_owned()),
                refund_state: None,
                attempt_token: "pay-1.sig".to_owned(),
                expires_at: 1793400000,
            },
            managed: ManagedBooking {
                id: "res-1".to_owned(),
                number: "BKG-1".to_owned(),
                state: "confirmed".to_owned(),
                version: 2,
                hotel_id: "hotel-1".to_owned(),
                hotel_name: "Hotel One".to_owned(),
                hotel_address: "1 Beach Road".to_owned(),
                hotel_email: "stay@hotel.example".to_owned(),
                hotel_phone: "+66 2 000 0000".to_owned(),
                guest_name: "Ada".to_owned(),
                guest_email: "ada@example.com".to_owned(),
                currency: "THB".to_owned(),
                total: 300000,
                payment_state: "received".to_owned(),
                history: vec![HistoryRow {
                    at: 1793200000,
                    action: "created".to_owned(),
                }],
                rooms: vec![ManagedRoom {
                    id: "room-1".to_owned(),
                    type_id: "deluxe".to_owned(),
                    rate_id: "flex".to_owned(),
                    room_name: "Deluxe Sea View".to_owned(),
                    arrival: "2026-11-01".to_owned(),
                    departure: "2026-11-03".to_owned(),
                    adults: 2,
                    child_ages: vec![7],
                    state: "reserved".to_owned(),
                    nights: vec![
                        Night {
                            date: "2026-11-01".to_owned(),
                            net: 100000,
                            service: 5000,
                            tax: 7000,
                            total: 112000,
                        },
                        Night {
                            date: "2026-11-02".to_owned(),
                            net: 100000,
                            service: 5000,
                            tax: 7000,
                            total: 112000,
                        },
                    ],
                    policy_text: Some("Pay at the hotel.".to_owned()),
                }],
                purchases: Purchases {
                    new_work: true,
                    settle_existing: false,
                    history: true,
                },
                editable_rates: vec![ManageRate {
                    id: "flex".to_owned(),
                    type_id: "deluxe".to_owned(),
                    name: "Flexible".to_owned(),
                    room_name: "Deluxe Sea View".to_owned(),
                }],
                refund_state: None,
                refunds: vec![RefundRow {
                    id: "refund-1".to_owned(),
                    amount_minor: 1000,
                    state: "requested".to_owned(),
                    reason: "guest".to_owned(),
                }],
                documents: vec![DocumentRow {
                    id: "doc-1".to_owned(),
                    kind: "invoice".to_owned(),
                    created_at: 1793200000000,
                }],
                due_at_hotel: 5000,
                pending_change: None,
            },
            document: GuestDocument {
                number: "PMS-doc-1".to_owned(),
                kind: "invoice".to_owned(),
                issued_at: 1793200000,
                date: "2026-11-01".to_owned(),
                hotel: "Hotel One".to_owned(),
                currency: "THB".to_owned(),
                guest: "Ada".to_owned(),
                guest_account: "Ada Lovelace".to_owned(),
                amount: 300000,
                due_at_issue: 0,
                entries: vec![DocumentEntry {
                    date: "2026-11-01".to_owned(),
                    description: "Room Deluxe".to_owned(),
                    net: 250000,
                    service: 15000,
                    tax: 35000,
                    total: 300000,
                }],
            },
            fail: None,
            catalog_fail: None,
            confirm_fail: None,
            cancel_fail: None,
        }
    }

    fn hit(&self, name: &'static str) {
        self.probe.lock().expect("probe lock").push(name);
    }

    fn failing(error: BookingError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }
}

impl BookingPort for Fake {
    fn directory<'a>(&'a self) -> Fut<'a, Vec<DirectoryEntry>> {
        self.hit("directory");
        let rows = self.directory.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(rows),
            }
        })
    }

    fn catalog<'a>(&'a self) -> Fut<'a, Vec<Hotel>> {
        self.hit("catalog");
        let hotels = self.hotels.clone();
        let fail = self.catalog_fail.clone().or_else(|| self.fail.clone());
        let gate = self.catalog_gate.clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                GateWait { gate }.await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(hotels),
            }
        })
    }

    fn get_hotel<'a>(
        &'a self,
        _search: &'a SearchInput,
        property_id: &'a str,
    ) -> Fut<'a, Option<HotelRecordData>> {
        self.hit("get_hotel");
        let found = if self.stale {
            Some(self.record.clone())
        } else {
            (self.record.hotel.id == property_id).then(|| self.record.clone())
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn offers<'a>(&'a self, _search: &'a SearchInput) -> Fut<'a, Vec<HotelRecordData>> {
        self.hit("offers");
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
    ) -> Fut<'a, Option<PaymentStatus>> {
        self.hit("payment_status");
        let found = if self.stale {
            Some(self.payment.clone())
        } else {
            (self.payment.attempt_token == attempt
                && property_id.is_none_or(|want| want == self.payment.hotel_id))
            .then(|| self.payment.clone())
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn manage<'a>(&'a self, token: &'a str) -> Fut<'a, ManagedBooking> {
        self.hit("manage");
        let found = (token == "mgmt-1").then(|| self.managed.clone());
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => found.ok_or_else(|| BookingError::Unauthorized),
            }
        })
    }

    fn document<'a>(
        &'a self,
        token: &'a str,
        document_id: &'a str,
    ) -> Fut<'a, Option<GuestDocument>> {
        self.hit("document");
        if token != "mgmt-1" {
            let fail = self.fail.clone();
            return Box::pin(async move {
                match fail {
                    Some(error) => Err(error),
                    None => Err(BookingError::Unauthorized),
                }
            });
        }
        let found =
            (self.document.number == format!("PMS-{document_id}")).then(|| self.document.clone());
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn recover<'a>(&'a self, _number: &'a str, _email: &'a str) -> Fut<'a, String> {
        self.hit("recover");
        let fail = self.fail.clone();
        let calls = self.recover_calls.clone();
        let gate = self.recover_gate.clone();
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            if let Some(gate) = gate {
                GateWait { gate }.await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(RECOVERY_MESSAGE.to_owned()),
            }
        })
    }

    fn quote<'a>(
        &'a self,
        property_id: &'a str,
        _rooms: &'a [RoomChoice],
    ) -> Fut<'a, QuoteGrant> {
        self.hit("quote");
        let grant = (self.record.hotel.id == property_id).then(|| QuoteGrant {
            token: "quote-1.sig".to_owned(),
            quote: sample_quote(),
        });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => grant.ok_or_else(|| BookingError::NotFound),
            }
        })
    }

    fn reserve<'a>(&'a self, input: &'a ReserveIn, _key: &'a str) -> Fut<'a, Receipt> {
        self.hit("reserve");
        let receipt = Receipt {
            id: "res-1".to_owned(),
            number: "BKG-1".to_owned(),
            version: 1,
            state: "confirmed".to_owned(),
            hotel_id: input.property_id.clone(),
            hotel_name: "Hotel One".to_owned(),
            guest_name: input.guest.name.clone(),
            guest_email: input.guest.email.clone(),
            currency: "THB".to_owned(),
            total: 300000,
            payment_state: "received".to_owned(),
            management_token: "mgmt-1".to_owned(),
            attempt_token: None,
            checkout_url: None,
            expires_at: None,
            refund_state: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn change_quote<'a>(
        &'a self,
        token: &'a str,
        kind: ChangeKind,
        items: &'a [EditRoom],
    ) -> Fut<'a, ChangeQuote> {
        self.hit("change_quote");
        let found = (token == "mgmt-1").then(|| {
            let change = kind == ChangeKind::Change;
            let mut due_now = 0;
            let mut rows = Vec::new();
            for edit in items {
                if change {
                    due_now += 300000;
                }
                rows.push(ChangeItem {
                    stay_id: edit.stay_id.clone(),
                    old_total: 300000,
                    new_total: if change { 300000 } else { 0 },
                    fee: 0,
                    due_at_hotel: 0,
                    due_now: if change { 300000 } else { 0 },
                    refund: 0,
                    quote: if change { Some(sample_quote()) } else { None },
                });
            }
            ChangeQuote {
                token: "prop-1.sig".to_owned(),
                kind,
                reservation_id: "res-1".to_owned(),
                version: 2,
                expires_at: 9_999_999_999_999,
                due_now,
                refund: 0,
                fee: 0,
                items: rows,
            }
        });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => found.ok_or_else(|| BookingError::Unauthorized),
            }
        })
    }

    fn change_confirm<'a>(
        &'a self,
        token: &'a str,
        _kind: ChangeKind,
        _proposal_token: &'a str,
        _version: i64,
        _key: &'a str,
        booking_id: &'a str,
        booking_number: &'a str,
    ) -> Fut<'a, ChangeReceipt> {
        self.hit("change_confirm");
        let found = (token == "mgmt-1").then(|| ChangeReceipt {
            id: booking_id.to_owned(),
            number: booking_number.to_owned(),
            state: "confirmed".to_owned(),
            checkout_url: None,
            attempt_token: None,
            expires_at: None,
        });
        let fail = self.confirm_fail.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => found.ok_or_else(|| BookingError::Unauthorized),
            }
        })
    }

    fn cancel_booking<'a>(
        &'a self,
        token: &'a str,
        _key: &'a str,
        _version: i64,
        booking_id: &'a str,
        booking_number: &'a str,
    ) -> Fut<'a, ChangeReceipt> {
        self.hit("cancel_booking");
        let found = (token == "mgmt-1"
            && booking_id == self.managed.id
            && booking_number == self.managed.number)
            .then(|| ChangeReceipt {
                id: booking_id.to_owned(),
                number: booking_number.to_owned(),
                state: "cancelled".to_owned(),
                checkout_url: None,
                attempt_token: None,
                expires_at: None,
            });
        let fail = self.cancel_fail.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => found.ok_or_else(|| BookingError::Unauthorized),
            }
        })
    }
}

#[test]
fn hotel_list_renders_rows_and_search_form() {
    let rendered = render(list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Hotels");
    assert_has(&rendered, "Search availability");
    assert_has(&rendered, "Check-in");
    assert_has(&rendered, "Check-out");
    assert_has(&rendered, "Hotel One");
    assert_has(&rendered, "1 Beach Road");
    assert_has(&rendered, "Asia/Bangkok");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn hotel_list_unauthorized_shows_link_message() {
    let fake = Fake::failing(BookingError::Unauthorized);
    let rendered = render(list_root, props(fake, ""));
    assert_has(&rendered, "Link not valid");
    assert_has(&rendered, "no longer valid");
    assert_lacks(&rendered, "1 Beach Road");
}

#[test]
fn hotel_record_renders_hotel_offers_and_selection() {
    let rendered = render(record_root, props(Fake::sample(), "hotel-1"));
    assert_has(&rendered, "Hotel One");
    assert_has(&rendered, "Sea view stay");
    assert_has(&rendered, "1 Beach Road");
    assert_has(&rendered, "14:00");
    assert_has(&rendered, "Asia/Bangkok");
    assert_has(&rendered, "deluxe");
    assert_has(&rendered, "Sea view");
    assert_has(&rendered, "Offers");
    assert_has(&rendered, "Deluxe Sea View");
    assert_has(&rendered, "3,000.00 THB");
    assert_has(&rendered, "Add room to selection");
    assert_has(&rendered, "Review price and policy");
    assert_lacks(&rendered, "Your selection");
    assert_lacks(&rendered, "Full name");
    assert_lacks(&rendered, "Special requests");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn hotel_record_missing_shows_not_found() {
    let rendered = render(record_root, props(Fake::sample(), "hotel-9"));
    assert_has(&rendered, "Hotel not found");
    assert_has(&rendered, "That booking record was not found.");
    assert_lacks(&rendered, "Deluxe Sea View");
}

#[test]
fn hotel_record_unauthorized_shows_link_message() {
    let fake = Fake::failing(BookingError::Unauthorized);
    let rendered = render(record_root, props(fake, "hotel-1"));
    assert_has(&rendered, "Link not valid");
    assert_has(&rendered, "no longer valid");
    assert_lacks(&rendered, "Deluxe Sea View");
}

#[test]
fn payment_record_renders_status_and_manage_link() {
    let rendered = render(payment_root, props(Fake::sample(), "hotel-1"));
    assert_has(&rendered, "Booking payment");
    assert_has(&rendered, "BKG-1");
    assert_has(&rendered, "Hotel One");
    assert_has(&rendered, "paid");
    assert_has(&rendered, "received");
    assert_has(&rendered, "Manage booking");
    assert_has(&rendered, "/book/acme/manage#token=mgmt-1");
}

#[test]
fn payment_record_missing_shows_not_found() {
    let rendered = render(payment_root, props(Fake::sample(), "hotel-2"));
    assert_has(&rendered, "Booking payment not found");
    assert_has(&rendered, "That booking record was not found.");
    assert_lacks(&rendered, "Manage booking");
}

#[test]
fn manage_record_renders_booking_rooms_and_recover() {
    let rendered = render(manage_root, props(Fake::sample(), "mgmt-1"));
    assert_has(&rendered, "BKG-1");
    assert_has(&rendered, "Hotel One");
    assert_has(&rendered, "confirmed");
    assert_has(&rendered, "received");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "ada@example.com");
    assert_has(&rendered, "3,000.00 THB");
    assert_has(&rendered, "50.00 THB");
    assert_has(&rendered, "Rooms");
    assert_has(&rendered, "Deluxe Sea View");
    assert_has(&rendered, "2026-11-01");
    assert_has(&rendered, "2026-11-03");
    assert_has(&rendered, "reserved");
    assert_has(&rendered, "Pay at the hotel.");
    assert_has(&rendered, "Change selected rooms");
    assert_has(&rendered, "Cancel selected rooms");
    assert_has(&rendered, "Refresh booking");
    assert_has(&rendered, "Refunds");
    assert_has(&rendered, "10.00 THB");
    assert_has(&rendered, "Awaiting independent approval");
    assert_has(&rendered, "Documents");
    assert_has(&rendered, "2026-10-28");
    assert_has(&rendered, "Booking history");
    assert_has(&rendered, "created");
    assert_has(&rendered, "Find your booking");
    assert_has(&rendered, "Email a private link");
}

#[test]
fn manage_record_unauthorized_shows_link_and_recover() {
    let rendered = render(manage_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Link not valid");
    assert_has(&rendered, "no longer valid");
    assert_has(&rendered, "Find your booking");
    assert_lacks(&rendered, "Change selected rooms");
}

#[test]
fn manage_record_switch_to_unauthorized_drops_stale_details() {
    install_converter();
    let gate = Arc::new(AtomicBool::new(false));
    let switch_props = ManageSwitchProps {
        port: Port(Arc::new(Fake::sample())),
        gate: gate.clone(),
    };
    let mut dom = VirtualDom::new_with_props(manage_switch_root, switch_props);
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle_tree(&mut dom, &mut tree);
    let authorized = tree.text_of(0);
    assert!(
        authorized.contains("Deluxe Sea View"),
        "authorized room missing: {authorized:?}"
    );
    assert!(
        authorized.contains("invoice"),
        "authorized document missing: {authorized:?}"
    );
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    settle_tree(&mut dom, &mut tree);
    let denied = tree.text_of(0);
    assert!(
        denied.contains("Link not valid"),
        "missing unauthorized response: {denied:?}"
    );
    assert!(
        denied.contains("no longer valid"),
        "missing unauthorized response: {denied:?}"
    );
    assert!(
        denied.contains("Find your booking"),
        "missing recover panel: {denied:?}"
    );
    for stale in [
        "Deluxe Sea View",
        "Change selected rooms",
        "ada@example.com",
        "invoice",
        "2026-10-28",
    ] {
        assert!(
            !denied.contains(stale),
            "stale {stale:?} in rendered text: {denied:?}"
        );
    }
}

#[test]
fn document_record_renders_document() {
    let rendered = render(document_root, props(Fake::sample(), "doc-1"));
    assert_has(&rendered, "Booking document");
    assert_has(&rendered, "PMS-doc-1");
    assert_has(&rendered, "invoice");
    assert_has(&rendered, "Hotel One");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "Guest account");
    assert_has(&rendered, "Ada Lovelace");
    assert_has(&rendered, "2026-11-01");
    assert_has(&rendered, "3,000.00 THB");
    assert_has(&rendered, "Room Deluxe");
}

#[test]
fn document_record_missing_shows_not_found() {
    let rendered = render(document_root, props(Fake::sample(), "doc-9"));
    assert_has(&rendered, "Document not found");
    assert_has(&rendered, "That booking record was not found.");
    assert_lacks(&rendered, "Room Deluxe");
}

#[test]
fn recover_record_renders_form() {
    let rendered = render(recover_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Find your booking");
    assert_has(&rendered, "Confirmation number");
    assert_has(&rendered, "Booking email");
    assert_has(&rendered, "Email a private link");
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn payment_record_renders_checkout_and_refund_without_manage_link() {
    let mut fake = Fake::sample();
    fake.payment.checkout_url = Some("https://checkout.stripe.com/c/pay/cs_1".to_owned());
    fake.payment.refund_state = Some("requested".to_owned());
    fake.payment.management_token = None;
    let rendered = render(payment_root, props(fake, "hotel-1"));
    assert_has(&rendered, "Booking payment");
    assert_has(&rendered, "BKG-1");
    assert_has(&rendered, "requested");
    assert_has(&rendered, "Checkout");
    assert_has(&rendered, "Continue to payment");
    assert_has(&rendered, "https://checkout.stripe.com/c/pay/cs_1");
    assert_lacks(&rendered, "Manage booking");
}

#[test]
fn payment_record_pending_shows_waiting_and_checking_again() {
    let mut fake = Fake::sample();
    fake.payment.state = "payment_pending".to_owned();
    fake.payment.checkout_url = Some("https://checkout.stripe.com/c/pay/cs_1".to_owned());
    let rendered = render(payment_root, props(fake, "hotel-1"));
    assert_has(&rendered, "Waiting for payment");
    assert_has(
        &rendered,
        "Your room is held for 30 minutes. Complete payment in Stripe Checkout.",
    );
    assert_has(&rendered, "Checking again automatically");
    assert_has(&rendered, "Continue to payment");
    assert_has(&rendered, "Manage booking");
}

#[test]
fn payment_record_confirmed_received_shows_terminal_copy() {
    let mut fake = Fake::sample();
    fake.payment.state = "confirmed".to_owned();
    let rendered = render(payment_root, props(fake, "hotel-1"));
    assert_has(&rendered, "Booking confirmed");
    assert_has(
        &rendered,
        "Payment confirmed. A confirmation email and private management link are on the way.",
    );
    assert_lacks(&rendered, "Checking again automatically");
}

#[test]
fn manage_record_with_pending_change_shows_awaiting_payment_notice() {
    let mut fake = Fake::sample();
    fake.managed.pending_change = Some(PendingChange {
        attempt_token: "pay-1.sig".to_owned(),
        expires_at: 1793500000,
    });
    let rendered = render(manage_root, props(fake, "mgmt-1"));
    assert_has(&rendered, "BKG-1");
    assert_has(
        &rendered,
        "Your original booking remains confirmed while the change awaits payment.",
    );
    assert_has(&rendered, "Refresh payment status");
    assert_lacks(&rendered, "pay-1.sig");
}

#[test]
fn hotel_record_renders_galleries_and_room_details() {
    let rendered = render(record_root, props(Fake::sample(), "hotel-1"));
    assert_has(&rendered, "img");
    assert_has(
        &rendered,
        "/api/public/holdings/acme/media-publications/img-1/content",
    );
    assert_has(&rendered, "Front");
    assert_has(
        &rendered,
        "/api/public/holdings/acme/media-publications/room-1/content",
    );
    assert_has(&rendered, "Deluxe room");
    assert_has(&rendered, "King bed");
    assert_has(&rendered, "32 m²");
    assert_has(&rendered, "Sea-view balcony");
}

#[test]
fn hotel_list_renders_hotel_gallery() {
    let rendered = render(list_root, props(Fake::sample(), "hotel-1"));
    assert_has(
        &rendered,
        "/api/public/holdings/acme/media-publications/img-1/content",
    );
    assert_has(&rendered, "Hotel One");
}

#[test]
fn hotel_record_without_images_renders_no_gallery() {
    let mut fake = Fake::sample();
    fake.record.hotel.images.clear();
    fake.record.hotel.rooms[0].images.clear();
    fake.record.hotel.rooms[0].beds.clear();
    fake.record.hotel.rooms[0].size_sqm = None;
    fake.record.hotel.rooms[0].amenities.clear();
    let rendered = render(record_root, props(fake, "hotel-1"));
    assert_has(&rendered, "Hotel One");
    assert_lacks(&rendered, "media-publications");
    assert_lacks(&rendered, "King bed");
}

#[test]
fn document_record_unauthorized_hides_document_and_download() {
    let denied = render(
        document_root,
        props(Fake::failing(BookingError::Unauthorized), "doc-1"),
    );
    assert_has(&denied, "Link not valid");
    assert_lacks(&denied, "Download document");
    assert_lacks(&denied, "PMS-doc-1");
    assert_lacks(&denied, "Ada Lovelace");
    assert_lacks(&denied, "Room Deluxe");
    let allowed = render(document_root, props(Fake::sample(), "doc-1"));
    assert_has(&allowed, "Download document");
}

#[test]
fn directory_record_pins_links_and_hides_denied() {
    let allowed = render(directory_root, props(Fake::sample(), ""));
    assert_has(&allowed, "Find a stay that feels right.");
    assert_has(&allowed, "Our hotels");
    assert_has(&allowed, "Acme Directory Hotel");
    assert_has(&allowed, "Globex Directory Hotel");
    assert_has(&allowed, "Acme sea view");
    assert_has(&allowed, "Globex hill view");
    assert_has(&allowed, "1 Acme Road");
    assert_has(&allowed, "2 Globex Road");
    assert_has(&allowed, "/book/acme/h-1");
    assert_has(&allowed, "/book/globex/h-1");
    assert_has(&allowed, "/book/acme/manage");
    assert_has(&allowed, "/book/globex/manage");
    assert_has(&allowed, "View hotel");
    assert_has(&allowed, "Manage booking");
    let mut denied_props = props(Fake::sample(), "");
    denied_props.product = Some("pms".to_owned());
    let denied = render(directory_root, denied_props);
    assert_has(&denied, "Hotel not found");
    assert_lacks(&denied, "Our hotels");
    assert_lacks(&denied, "Acme Directory Hotel");
    assert_lacks(&denied, "/book/acme/h-1");
    let stale = render(
        directory_root,
        props(Fake::failing(BookingError::Unauthorized), ""),
    );
    assert_has(&stale, "Link not valid");
    assert_has(&stale, "no longer valid");
    assert_lacks(&stale, "Acme Directory Hotel");
    assert_lacks(&stale, "/book/acme/h-1");
}

#[test]
fn directory_unsupported_entries_render_static_without_extra_port_calls() {
    let mut fake = Fake::sample();
    fake.directory = vec![
        DirectoryEntry {
            slug: "acme".to_owned(),
            id: "h-1".to_owned(),
            name: "Supported Hotel".to_owned(),
            description: "Supported sea view".to_owned(),
            address: "1 Supported Road".to_owned(),
            images: vec![HotelImage {
                publication_id: "supported-img".to_owned(),
                alt: "Supported front".to_owned(),
            }],
        },
        DirectoryEntry {
            slug: String::new(),
            id: "h-2".to_owned(),
            name: "Blank Slug Hotel".to_owned(),
            description: "Blank slug view".to_owned(),
            address: "2 Blank Slug Road".to_owned(),
            images: vec![HotelImage {
                publication_id: "blank-slug-img".to_owned(),
                alt: "Blank slug front".to_owned(),
            }],
        },
        DirectoryEntry {
            slug: "acme".to_owned(),
            id: String::new(),
            name: "Blank Id Hotel".to_owned(),
            description: "Blank id view".to_owned(),
            address: "3 Blank Id Road".to_owned(),
            images: vec![HotelImage {
                publication_id: "blank-id-img".to_owned(),
                alt: "Blank id front".to_owned(),
            }],
        },
        DirectoryEntry {
            slug: "acme".to_owned(),
            id: "  ".to_owned(),
            name: "Space Id Hotel".to_owned(),
            description: "Space id view".to_owned(),
            address: "4 Space Id Road".to_owned(),
            images: vec![HotelImage {
                publication_id: "space-id-img".to_owned(),
                alt: "Space id front".to_owned(),
            }],
        },
    ];
    let probe = fake.probe.clone();
    let rendered = render(directory_root, props(fake, ""));
    assert_has(&rendered, "Supported Hotel");
    assert_has(&rendered, "/book/acme/h-1");
    assert_has(&rendered, "/book/acme/manage");
    assert_has(&rendered, "media-publications/supported-img/content");
    for needle in [
        "Blank Slug Hotel",
        "Blank slug view",
        "2 Blank Slug Road",
        "Blank Id Hotel",
        "Blank id view",
        "3 Blank Id Road",
        "Space Id Hotel",
        "Space id view",
        "4 Space Id Road",
    ] {
        assert_has(&rendered, needle);
    }
    assert_lacks(&rendered, "media-publications/blank-slug-img");
    assert_lacks(&rendered, "media-publications/blank-id-img");
    assert_lacks(&rendered, "media-publications/space-id-img");
    assert_lacks(&rendered, "/book//h-2");
    assert_lacks(&rendered, "/book/acme/%20%20");
    assert_eq!(
        rendered
            .texts
            .iter()
            .filter(|text| text.trim() == "View hotel")
            .count(),
        1
    );
    let calls = probe.lock().expect("probe lock").clone();
    assert!(!calls.is_empty(), "directory fetch was not probed");
    assert!(
        calls.iter().all(|call| *call == "directory"),
        "unexpected port calls {calls:?}"
    );
    assert!(
        !calls.contains(&"offers"),
        "directory rendering must not call offers {calls:?}"
    );
    let denied_fake = Fake::sample();
    let denied_probe = denied_fake.probe.clone();
    let mut denied_props = props(denied_fake, "");
    denied_props.product = Some("pms".to_owned());
    let denied = render(directory_root, denied_props);
    assert_has(&denied, "Hotel not found");
    assert_lacks(&denied, "Acme Directory Hotel");
    assert!(
        denied_probe.lock().expect("probe lock").is_empty(),
        "unsupported product entry must not call the port"
    );
}

#[test]
fn hotel_record_stale_reply_renders_loading_without_offers() {
    let allowed = render(record_root, props(Fake::sample(), "hotel-1"));
    assert_has(&allowed, "Deluxe Sea View");
    assert_has(&allowed, "Add room to selection");
    let mut stale_fake = Fake::sample();
    stale_fake.stale = true;
    let stale = render(record_root, props(stale_fake, "hotel-2"));
    assert_has(&stale, "Loading");
    assert_lacks(&stale, "Hotel One");
    assert_lacks(&stale, "Sea view stay");
    assert_lacks(&stale, "Deluxe Sea View");
    assert_lacks(&stale, "Offers");
    assert_lacks(&stale, "Add room to selection");
    assert_lacks(&stale, "3,000.00 THB");
}

#[test]
fn payment_record_stale_reply_renders_loading_without_status() {
    let allowed = render(payment_root, props(Fake::sample(), "hotel-1"));
    assert_has(&allowed, "BKG-1");
    assert_has(&allowed, "Manage booking");
    let mut stale_fake = Fake::sample();
    stale_fake.stale = true;
    stale_fake.payment.hotel_id = "hotel-9".to_owned();
    let stale = render(payment_root, props(stale_fake, "hotel-1"));
    assert_has(&stale, "Loading");
    assert_lacks(&stale, "BKG-1");
    assert_lacks(&stale, "Manage booking");
    assert_lacks(&stale, "/book/acme/manage#token=mgmt-1");
    let mut wrong_attempt = Fake::sample();
    wrong_attempt.stale = true;
    wrong_attempt.payment.attempt_token = "pay-9.sig".to_owned();
    let mismatched = render(payment_root, props(wrong_attempt, "hotel-1"));
    assert_has(&mismatched, "Loading");
    assert_lacks(&mismatched, "BKG-1");
    assert_lacks(&mismatched, "Manage booking");
}

struct FormText {
    value: String,
}

impl dioxus::html::HasFileData for FormText {
    fn files(&self) -> Vec<dioxus::html::FileData> {
        Vec::new()
    }
}

impl dioxus::html::HasFormData for FormText {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, dioxus::html::FormValue)> {
        vec![(
            "value".to_owned(),
            dioxus::html::FormValue::Text(self.value.clone()),
        )]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Click;

impl dioxus::html::InteractionLocation for Click {
    fn client_coordinates(&self) -> dioxus::html::geometry::ClientPoint {
        dioxus::html::geometry::ClientPoint::new(0.0, 0.0)
    }

    fn screen_coordinates(&self) -> dioxus::html::geometry::ScreenPoint {
        dioxus::html::geometry::ScreenPoint::new(0.0, 0.0)
    }

    fn page_coordinates(&self) -> dioxus::html::geometry::PagePoint {
        dioxus::html::geometry::PagePoint::new(0.0, 0.0)
    }
}

impl dioxus::html::InteractionElementOffset for Click {
    fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
        dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
    }
}

impl dioxus::html::ModifiersInteraction for Click {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::PointerInteraction for Click {
    fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
        None
    }

    fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
        dioxus::html::input_data::MouseButtonSet::empty()
    }
}

impl dioxus::html::HasMouseData for Click {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Conv;

impl dioxus::html::HtmlEventConverter for Conv {
    fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
    fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
    fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
    fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
    fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
    fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
    fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
    fn convert_form_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData {
        let data = e.downcast::<FormText>().expect("form text events carry text");
        dioxus::html::FormData::new(FormText {
            value: data.value.clone(),
        })
    }
    fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
    fn convert_keyboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData { panic!("unsupported") }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
        let _ = e.downcast::<Click>().expect("click events carry click data");
        dioxus::html::MouseData::new(Click)
    }
    fn convert_pointer_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::PointerData { panic!("unsupported") }
    fn convert_resize_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ResizeData { panic!("unsupported") }
    fn convert_scroll_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ScrollData { panic!("unsupported") }
    fn convert_selection_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::SelectionData { panic!("unsupported") }
    fn convert_toggle_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ToggleData { panic!("unsupported") }
    fn convert_touch_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TouchData { panic!("unsupported") }
    fn convert_transition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TransitionData { panic!("unsupported") }
    fn convert_visible_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::VisibleData { panic!("unsupported") }
    fn convert_wheel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::WheelData { panic!("unsupported") }
}

fn install_converter() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

struct TreeEl {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct Tree {
    els: Vec<TreeEl>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![TreeEl {
                tag: String::new(),
                text: String::new(),
                attrs: Vec::new(),
                kids: Vec::new(),
                parent: None,
            }],
            by_id: HashMap::from([(0, 0)]),
            stack: Vec::new(),
        }
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("mutation stack")
    }

    fn detach(&mut self, idx: usize) {
        if let Some(parent) = self.els[idx].parent.take() {
            self.els[parent].kids.retain(|kid| *kid != idx);
        }
    }

    fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
        for (offset, item) in items.iter().enumerate() {
            self.detach(*item);
            self.els[*item].parent = Some(parent);
            self.els[parent].kids.insert(at + offset, *item);
        }
    }

    fn clone_sub(&mut self, idx: usize) -> usize {
        let src = &self.els[idx];
        let copy = TreeEl {
            tag: src.tag.clone(),
            text: src.text.clone(),
            attrs: src.attrs.clone(),
            kids: Vec::new(),
            parent: None,
        };
        let at = self.els.len();
        self.els.push(copy);
        let kids = self.els[idx].kids.clone();
        for kid in kids {
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }

    fn apply(&mut self, mutations: Mutations) {
        for edit in mutations.edits {
            match edit {
                Mutation::PushId { id } => {
                    let node = self.by_id[&id.raw()];
                    self.stack.push(node);
                }
                Mutation::SetId { id } => {
                    let node = self.top();
                    self.by_id.insert(id.raw(), node);
                }
                Mutation::Child { index } => {
                    let parent = self.top();
                    let kid = self.els[parent].kids[index];
                    *self.stack.last_mut().expect("mutation stack") = kid;
                }
                Mutation::Pop => {
                    self.stack.pop();
                }
                Mutation::CreateElement { tag, .. } => {
                    let at = self.els.len();
                    self.els.push(TreeEl {
                        tag,
                        text: String::new(),
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    self.els.push(TreeEl {
                        tag: String::new(),
                        text: value,
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::Clone => {
                    let node = self.top();
                    let copy = self.clone_sub(node);
                    *self.stack.last_mut().expect("mutation stack") = copy;
                }
                Mutation::AppendChildren { m } => {
                    let parent_at = self.stack.len() - m - 1;
                    let parent = self.stack[parent_at];
                    let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                    let at = self.els[parent].kids.len();
                    self.insert(parent, at, &items);
                }
                Mutation::ReplaceWith { m } => {
                    let target_at = self.stack.len() - m - 1;
                    let target = self.stack[target_at];
                    let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                    self.stack.pop();
                    if let Some(parent) = self.els[target].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == target)
                            .expect("replace target");
                        self.detach(target);
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertAfter { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor")
                            + 1;
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertBefore { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { name, value, .. } => {
                    let node = self.top();
                    let text = match value {
                        AttributeValue::Text(found) => Some(found),
                        AttributeValue::Int(found) => Some(found.to_string()),
                        AttributeValue::Float(found) => Some(found.to_string()),
                        AttributeValue::Bool(found) => Some(found.to_string()),
                        AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                    };
                    self.els[node].attrs.retain(|(key, _)| *key != name);
                    if let Some(text) = text {
                        self.els[node].attrs.push((name, text));
                    }
                }
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
                }
                Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        let mut text = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            text.push_str(&self.text_of(kid));
        }
        text
    }

    fn id_of(&self, node: usize) -> ElementId {
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("element id")
    }

    fn field_id(&self, html_id: &str) -> ElementId {
        fn walk(tree: &Tree, idx: usize, html_id: &str, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, html_id, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, html_id, &mut live);
        let node = live
            .into_iter()
            .find(|idx| {
                self.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "id" && value == html_id)
            })
            .expect("field element");
        self.id_of(node)
    }

    fn button_id(&self, label: &str) -> ElementId {
        fn walk(tree: &Tree, idx: usize, label: &str, out: &mut Vec<usize>) {
            if tree.els[idx].tag == "button" && tree.text_of(idx).trim() == label {
                out.push(idx);
            }
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, label, out);
            }
        }
        let mut found = Vec::new();
        walk(self, 0, label, &mut found);
        let node = *found.first().expect("button element");
        self.id_of(node)
    }

    fn check_id(&self, label: &str) -> ElementId {
        fn walk(tree: &Tree, idx: usize, label: &str, out: &mut Vec<usize>) {
            if tree.els[idx].tag == "input"
                && tree.els[idx]
                    .attrs
                    .iter()
                    .any(|(_, value)| value == label)
            {
                out.push(idx);
            }
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, label, out);
            }
        }
        let mut found = Vec::new();
        walk(self, 0, label, &mut found);
        self.id_of(*found.first().expect("checkbox element"))
    }
}

#[derive(Clone)]
struct BookingSwitchProps {
    first: Port,
    second: Port,
    gate: Arc<AtomicBool>,
}

impl PartialEq for BookingSwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.first == other.first
            && self.second == other.second
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn recover_switch_root(props: BookingSwitchProps) -> Element {
    let port = if props.gate.load(Ordering::Relaxed) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    RecoverRecord(port.0, "acme".to_owned())
}

#[derive(Clone)]
struct ManageSwitchProps {
    port: Port,
    gate: Arc<AtomicBool>,
}

impl PartialEq for ManageSwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn manage_switch_root(props: ManageSwitchProps) -> Element {
    let port = props.port.clone();
    let token = if props.gate.load(Ordering::Relaxed) {
        "gone"
    } else {
        "mgmt-1"
    };
    ManageRecord(port.0, "acme".to_owned(), token.to_owned())
}

fn manage_clear_root(props: ManageSwitchProps) -> Element {
    let port = props.port.clone();
    let token = if props.gate.load(Ordering::Relaxed) {
        ""
    } else {
        "mgmt-1"
    };
    ManageRecord(port.0, "acme".to_owned(), token.to_owned())
}

fn document_switch_root(props: ManageSwitchProps) -> Element {
    let port = props.port.clone();
    let token = if props.gate.load(Ordering::Relaxed) {
        "gone"
    } else {
        "mgmt-1"
    };
    DocumentRecord(port.0, "acme".to_owned(), token.to_owned(), "doc-1".to_owned())
}

#[derive(Clone)]
struct RecordSwitchProps {
    first: Port,
    second: Port,
    gate: Arc<AtomicBool>,
}

impl PartialEq for RecordSwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.first == other.first
            && self.second == other.second
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn record_switch_root(props: RecordSwitchProps) -> Element {
    let port = if props.gate.load(Ordering::Relaxed) {
        props.second.clone()
    } else {
        props.first.clone()
    };
    HotelRecord(port.0, "acme".to_owned(), "hotel-1".to_owned(), search())
}

#[derive(Clone)]
struct HotelNavigationProps {
    port: Port,
    stage: Arc<AtomicUsize>,
}

impl PartialEq for HotelNavigationProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port && Arc::ptr_eq(&self.stage, &other.stage)
    }
}

fn hotel_navigation_root(props: HotelNavigationProps) -> Element {
    let (slug, property) = match props.stage.load(Ordering::Relaxed) {
        1 => ("globex", "hotel-1"),
        2 => ("globex", "hotel-9"),
        _ => ("acme", "hotel-1"),
    };
    HotelRecord(
        props.port.0.clone(),
        slug.to_owned(),
        property.to_owned(),
        search(),
    )
}

fn settle_tree(dom: &mut VirtualDom, tree: &mut Tree) {
    for _ in 0..64 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        tree.apply(mutations);
        if done {
            break;
        }
    }
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
    calls: Arc<AtomicUsize>,
    gate: Arc<Gate>,
    other_calls: Option<Arc<AtomicUsize>>,
    other_gate: Option<Arc<Gate>>,
    flip_gate: Option<Arc<AtomicBool>>,
}

impl Live {
    fn start(fake: Fake) -> Self {
        install_converter();
        let calls = fake.recover_calls.clone();
        let gate = fake
            .recover_gate
            .clone()
            .expect("gated recover fake");
        let mut live = Self {
            dom: VirtualDom::new_with_props(recover_root, props(fake, "")),
            tree: Tree::new(),
            calls,
            gate,
            other_calls: None,
            other_gate: None,
            flip_gate: None,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switch(first: Fake, second: Fake) -> Self {
        install_converter();
        let calls = first.recover_calls.clone();
        let gate = first
            .recover_gate
            .clone()
            .expect("gated recover fake");
        let other_calls = second.recover_calls.clone();
        let other_gate = second
            .recover_gate
            .clone()
            .expect("gated recover fake");
        let flip_gate = Arc::new(AtomicBool::new(false));
        let props = BookingSwitchProps {
            first: Port(Arc::new(first)),
            second: Port(Arc::new(second)),
            gate: flip_gate.clone(),
        };
        let mut live = Self {
            dom: VirtualDom::new_with_props(recover_switch_root, props),
            tree: Tree::new(),
            calls,
            gate,
            other_calls: Some(other_calls),
            other_gate: Some(other_gate),
            flip_gate: Some(flip_gate),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn flip(&mut self) {
        self.flip_gate
            .as_ref()
            .expect("switch live")
            .store(true, Ordering::Relaxed);
        self.dom.mark_all_dirty();
        self.settle();
    }

    fn other_sent(&self) -> usize {
        self.other_calls
            .as_ref()
            .expect("switch live")
            .load(Ordering::SeqCst)
    }

    fn open_other(&mut self) {
        self.other_gate.as_ref().expect("switch live").open();
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn queue_click(&mut self, id: ElementId) {
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
    }

    fn click(&mut self, id: ElementId) {
        self.queue_click(id);
        self.settle();
    }

    fn fill(&mut self, html_id: &str, value: &str) {
        let id = self.tree.field_id(html_id);
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
                value: value.to_owned(),
            }))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
        self.settle();
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }

    fn sent(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

fn gated(fake: Fake) -> Fake {
    let mut fake = fake;
    fake.recover_gate = Some(Arc::new(Gate::default()));
    fake
}

fn gated_catalog(fake: Fake) -> Fake {
    let mut fake = fake;
    fake.catalog_gate = Some(Arc::new(Gate::default()));
    fake
}

fn filled(live: &mut Live) {
    live.fill("bk-rc-number", "BKG-1");
    live.fill("bk-rc-email", "ada@example.com");
}

#[test]
fn recover_submit_repeated_clicks_while_pending_send_once() {
    let mut live = Live::start(gated(Fake::sample()));
    filled(&mut live);
    assert!(live.showing("Email a private link"));
    assert_eq!(live.sent(), 0);
    let submit = live.tree.button_id("Email a private link");
    live.queue_click(submit);
    live.queue_click(submit);
    live.settle();
    assert_eq!(live.sent(), 1);
    assert!(live.showing("Sending…"));
    let sending = live.tree.button_id("Sending…");
    live.click(sending);
    live.settle();
    assert_eq!(live.sent(), 1);
    live.gate.open();
    live.settle();
    assert_eq!(live.sent(), 1);
    assert!(live.showing(RECOVERY_MESSAGE));
    assert!(live.showing("Email a private link"));
}

#[test]
fn recover_submit_unknown_outcome_retry_while_pending_sends_once_more() {
    let lost = "Connection broke before an answer arrived.";
    let fake = Fake::failing(BookingError::Unavailable(lost.to_owned()));
    let mut live = Live::start(gated(fake));
    filled(&mut live);
    let submit = live.tree.button_id("Email a private link");
    live.click(submit);
    assert_eq!(live.sent(), 1);
    assert!(live.showing("Sending…"));
    live.gate.open();
    live.settle();
    assert_eq!(live.sent(), 1);
    assert!(live.showing(lost));
    assert!(live.showing("Try again"));
    live.gate.shut();
    let retry = live.tree.button_id("Try again");
    live.queue_click(retry);
    live.queue_click(retry);
    live.settle();
    assert_eq!(live.sent(), 2);
    assert!(live.showing("Sending…"));
    let sending = live.tree.button_id("Sending…");
    live.click(sending);
    live.settle();
    assert_eq!(live.sent(), 2);
    live.gate.open();
    live.settle();
    assert_eq!(live.sent(), 2);
    assert!(live.showing(lost));
    assert!(live.showing("Try again"));
}

#[test]
fn public_hotel_shell_pins_manage_link_to_holding_without_token() {
    let mut wrong_props = props(Fake::sample(), "hotel-1");
    wrong_props.slug = "globex".to_owned();
    let wrong = render(record_root, wrong_props);
    assert_has(&wrong, "Hotel One");
    assert_has(&wrong, "/book/globex/manage");
    assert_lacks(&wrong, "/book/acme/manage");
    assert_lacks(&wrong, "mgmt-1");
    assert_lacks(&wrong, "#token=");

    let allowed = render(record_root, props(Fake::sample(), "hotel-1"));
    assert_has(&allowed, "/book/acme/manage");
    assert_lacks(&allowed, "mgmt-1");
    assert_lacks(&allowed, "#token=");

    let mut shell_props = props(Fake::sample(), "");
    shell_props.slug = "globex".to_owned();
    let shell = render(guest_shell_root, shell_props);
    assert_has(&shell, "Public hotel");
    assert_has(&shell, "/book/globex");
    assert_has(&shell, "/book/globex/manage");
    assert_lacks(&shell, "/book/acme/manage");
    assert_lacks(&shell, "mgmt-1");
    assert_lacks(&shell, "#token=");
}

#[test]
fn recover_delayed_old_port_error_never_shows_after_switch() {
    let old_error = "old session outcome lost";
    let first = gated(Fake::failing(BookingError::Unavailable(
        old_error.to_owned(),
    )));
    let mut live = Live::start_switch(first, gated(Fake::sample()));
    filled(&mut live);
    let submit = live.tree.button_id("Email a private link");
    live.click(submit);
    assert_eq!(live.sent(), 1);
    assert!(live.showing("Sending…"));
    live.flip();
    assert!(live.showing("Find your booking"));
    assert!(!live.showing(old_error));
    assert!(!live.showing(RECOVERY_MESSAGE));
    live.gate.open();
    live.settle();
    assert_eq!(live.sent(), 1);
    assert!(!live.showing(old_error));
    assert!(!live.showing(RECOVERY_MESSAGE));
    let before = live.other_sent();
    live.fill("bk-rc-email", "ada@example.com");
    let submit = live.tree.button_id("Email a private link");
    live.click(submit);
    assert_eq!(live.other_sent(), before + 1);
    assert!(live.showing("Sending…"));
    live.open_other();
    live.settle();
    assert_eq!(live.sent(), 1);
    assert!(live.showing(RECOVERY_MESSAGE));
    assert!(!live.showing(old_error));
}

#[test]
fn hotel_list_catalog_not_found_is_denied_without_search_or_rows() {
    let allowed = render(list_root, props(Fake::sample(), ""));
    assert_has(&allowed, "Search availability");
    assert_has(&allowed, "Hotel One");
    let denied = render(
        list_root,
        props(Fake::failing(BookingError::NotFound), ""),
    );
    assert_has(&denied, "Hotel not found");
    assert_has(&denied, "That booking record was not found.");
    assert_lacks(&denied, "Search availability");
    assert_lacks(&denied, "Check-in");
    assert_lacks(&denied, "Hotel One");
    assert_lacks(&denied, "1 Beach Road");
    assert_lacks(&denied, "Try again");
}

#[test]
fn hotel_record_catalog_not_found_is_denied_without_search_or_offers() {
    let allowed = render(record_root, props(Fake::sample(), "hotel-1"));
    assert_has(&allowed, "Deluxe Sea View");
    let denied = render(
        record_root,
        props(Fake::failing(BookingError::NotFound), "hotel-1"),
    );
    assert_has(&denied, "Hotel not found");
    assert_has(&denied, "That booking record was not found.");
    assert_lacks(&denied, "Search availability");
    assert_lacks(&denied, "Check-in");
    assert_lacks(&denied, "Hotel One");
    assert_lacks(&denied, "Deluxe Sea View");
    assert_lacks(&denied, "Add room to selection");
    assert_lacks(&denied, "Try again");
}

#[test]
fn hotel_record_catalog_denied_hides_matching_record_and_actions() {
    let allowed = render(record_root, props(Fake::sample(), "hotel-1"));
    assert_has(&allowed, "Deluxe Sea View");
    assert_has(&allowed, "Add room to selection");
    let mut denied_fake = Fake::sample();
    denied_fake.catalog_fail = Some(BookingError::NotFound);
    let denied = render(record_root, props(denied_fake, "hotel-1"));
    assert_has(&denied, "Hotel not found");
    assert_has(&denied, "That booking record was not found.");
    assert_lacks(&denied, "Hotel One");
    assert_lacks(&denied, "Deluxe Sea View");
    assert_lacks(&denied, "Add room to selection");
    assert_lacks(&denied, "Review price and policy");
    assert_lacks(&denied, "Search availability");
    assert_lacks(&denied, "3,000.00 THB");
    assert_lacks(&denied, "Try again");
}

#[test]
fn hotel_list_catalog_pending_shows_loading_without_search_or_rows() {
    let allowed = render(list_root, props(Fake::sample(), ""));
    assert_has(&allowed, "Search availability");
    assert_has(&allowed, "Hotel One");
    let pending = render(list_root, props(gated_catalog(Fake::sample()), ""));
    assert_has(&pending, "Loading");
    assert_lacks(&pending, "Search availability");
    assert_lacks(&pending, "Check-in");
    assert_lacks(&pending, "Hotel One");
    assert_lacks(&pending, "1 Beach Road");
}

#[test]
fn hotel_record_catalog_pending_shows_loading_without_search_or_offers() {
    let allowed = render(record_root, props(Fake::sample(), "hotel-1"));
    assert_has(&allowed, "Deluxe Sea View");
    let pending = render(
        record_root,
        props(gated_catalog(Fake::sample()), "hotel-1"),
    );
    assert_has(&pending, "Loading");
    assert_lacks(&pending, "Search availability");
    assert_lacks(&pending, "Check-in");
    assert_lacks(&pending, "Hotel One");
    assert_lacks(&pending, "Deluxe Sea View");
    assert_lacks(&pending, "Add room to selection");
    assert_lacks(&pending, "3,000.00 THB");
}

#[test]
fn hotel_record_switch_to_catalog_denied_port_drops_stale_offers() {
    install_converter();
    let gate = Arc::new(AtomicBool::new(false));
    let switch_props = RecordSwitchProps {
        first: Port(Arc::new(Fake::sample())),
        second: Port(Arc::new(Fake::failing(BookingError::NotFound))),
        gate: gate.clone(),
    };
    let mut dom = VirtualDom::new_with_props(record_switch_root, switch_props);
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle_tree(&mut dom, &mut tree);
    let allowed = tree.text_of(0);
    assert!(
        allowed.contains("Deluxe Sea View"),
        "allowed offer missing: {allowed:?}"
    );
    assert!(
        allowed.contains("Add room to selection"),
        "allowed selection missing: {allowed:?}"
    );
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    settle_tree(&mut dom, &mut tree);
    let denied = tree.text_of(0);
    assert!(
        denied.contains("Hotel not found"),
        "missing denied catalog response: {denied:?}"
    );
    for stale in [
        "Deluxe Sea View",
        "Add room to selection",
        "Search availability",
        "Check-in",
        "3,000.00 THB",
        "Try again",
    ] {
        assert!(
            !denied.contains(stale),
            "stale {stale:?} in rendered text: {denied:?}"
        );
    }
}

#[test]
fn hotel_record_branch_and_record_navigation_drop_stale_offers() {
    install_converter();
    let catalog_gate = Arc::new(Gate::default());
    catalog_gate.open();
    let mut fake = Fake::sample();
    fake.catalog_gate = Some(catalog_gate.clone());
    let stage = Arc::new(AtomicUsize::new(0));
    let navigation_props = HotelNavigationProps {
        port: Port(Arc::new(fake)),
        stage: stage.clone(),
    };
    let mut dom = VirtualDom::new_with_props(hotel_navigation_root, navigation_props);
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle_tree(&mut dom, &mut tree);
    let allowed = tree.text_of(0);
    assert!(
        allowed.contains("Deluxe Sea View"),
        "allowed offer missing: {allowed:?}"
    );
    catalog_gate.shut();
    stage.store(1, Ordering::Relaxed);
    dom.mark_all_dirty();
    settle_tree(&mut dom, &mut tree);
    let pending = tree.text_of(0);
    assert!(
        pending.contains("Loading"),
        "missing branch loading state: {pending:?}"
    );
    for stale in [
        "Hotel One",
        "Sea view stay",
        "Deluxe Sea View",
        "Add room to selection",
        "Search availability",
        "Check-in",
        "3,000.00 THB",
    ] {
        assert!(
            !pending.contains(stale),
            "stale {stale:?} in rendered text: {pending:?}"
        );
    }
    catalog_gate.open();
    settle_tree(&mut dom, &mut tree);
    let restored = tree.text_of(0);
    assert!(
        restored.contains("Deluxe Sea View"),
        "new branch offer missing: {restored:?}"
    );
    assert!(
        restored.contains("Add room to selection"),
        "new branch selection missing: {restored:?}"
    );
    stage.store(2, Ordering::Relaxed);
    dom.mark_all_dirty();
    settle_tree(&mut dom, &mut tree);
    let missing = tree.text_of(0);
    assert!(
        missing.contains("Hotel not found"),
        "missing navigated record response: {missing:?}"
    );
    for stale in ["Hotel One", "Deluxe Sea View", "Add room to selection"] {
        assert!(
            !missing.contains(stale),
            "stale {stale:?} in rendered text: {missing:?}"
        );
    }
}

fn tap(dom: &mut VirtualDom, tree: &mut Tree, label: &str) {
    let id = tree.button_id(label);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
    settle_tree(dom, tree);
}

fn drive_confirm(fake: Fake) -> (VirtualDom, Tree) {
    install_converter();
    let mut dom = VirtualDom::new_with_props(manage_root, props(fake, "mgmt-1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle_tree(&mut dom, &mut tree);
    let id = tree.check_id("Select Deluxe Sea View");
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: "on".to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "change", event, id);
    settle_tree(&mut dom, &mut tree);
    tap(&mut dom, &mut tree, "Change selected rooms");
    tap(&mut dom, &mut tree, "Review price and terms");
    tap(&mut dom, &mut tree, "Confirm changes");
    (dom, tree)
}

fn drive_cancel(fake: Fake) -> (VirtualDom, Tree) {
    install_converter();
    let mut dom = VirtualDom::new_with_props(manage_root, props(fake, "mgmt-1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle_tree(&mut dom, &mut tree);
    tap(&mut dom, &mut tree, "Cancel entire booking");
    tap(&mut dom, &mut tree, "Cancel entire booking");
    (dom, tree)
}

fn hits(probe: &Arc<Mutex<Vec<&'static str>>>, name: &'static str) -> usize {
    probe
        .lock()
        .expect("probe lock")
        .iter()
        .filter(|call| **call == name)
        .count()
}

#[test]
fn manage_action_confirm_definitive_discards() {
    let mut fake = Fake::sample();
    fake.confirm_fail = Some(BookingError::QuoteRejected("quote changed".to_owned()));
    let probe = fake.probe.clone();
    let (mut dom, mut tree) = drive_confirm(fake);
    let text = tree.text_of(0);
    assert!(
        text.contains("quote changed"),
        "missing confirm error: {text:?}"
    );
    assert!(
        text.contains("Your original confirmation was rejected. Discard it to review new changes."),
        "missing definitive notice: {text:?}"
    );
    assert!(
        text.contains("Discard and start over"),
        "missing discard action: {text:?}"
    );
    assert!(
        !text.contains("Recover original confirmation"),
        "definitive error offered replay: {text:?}"
    );
    assert!(
        !text.contains("result of your original confirmation is uncertain"),
        "definitive error shown as uncertain: {text:?}"
    );
    tap(&mut dom, &mut tree, "Discard and start over");
    let text = tree.text_of(0);
    assert!(
        !text.contains("was rejected. Discard it"),
        "discard kept rejected notice: {text:?}"
    );
    assert!(
        !text.contains("quote changed"),
        "discard kept confirm error: {text:?}"
    );
    assert!(
        text.contains("Confirm changes"),
        "discard lost the proposal: {text:?}"
    );
    assert_eq!(hits(&probe, "change_confirm"), 1);
}

#[test]
fn manage_action_confirm_unavailable_recovers() {
    let mut fake = Fake::sample();
    fake.confirm_fail = Some(BookingError::Unavailable(
        "confirmation outcome unknown".to_owned(),
    ));
    let (_, tree) = drive_confirm(fake);
    let text = tree.text_of(0);
    assert!(
        text.contains("confirmation outcome unknown"),
        "missing confirm error: {text:?}"
    );
    assert!(
        text.contains(
            "The result of your original confirmation is uncertain. Recover it before making other changes."
        ),
        "missing uncertain notice: {text:?}"
    );
    assert!(
        text.contains("Recover original confirmation"),
        "missing recover action: {text:?}"
    );
    assert!(
        !text.contains("Discard and start over"),
        "uncertain error offered discard: {text:?}"
    );
    assert!(
        !text.contains("was rejected. Discard it"),
        "uncertain error shown as rejected: {text:?}"
    );
}

#[test]
fn manage_action_cancel_definitive_discards() {
    let mut fake = Fake::sample();
    fake.managed.purchases.settle_existing = true;
    fake.cancel_fail = Some(BookingError::Invalid("cancellation rejected".to_owned()));
    let probe = fake.probe.clone();
    let (mut dom, mut tree) = drive_cancel(fake);
    let text = tree.text_of(0);
    assert!(
        text.contains("cancellation rejected"),
        "missing cancel error: {text:?}"
    );
    assert!(
        text.contains("Your original cancellation was rejected. Discard it before trying again."),
        "missing definitive notice: {text:?}"
    );
    assert!(
        text.contains("Discard and start over"),
        "missing discard action: {text:?}"
    );
    assert!(
        !text.contains("Recover original cancellation"),
        "definitive error offered replay: {text:?}"
    );
    assert!(
        !text.contains("result of your original cancellation is uncertain"),
        "definitive error shown as uncertain: {text:?}"
    );
    tap(&mut dom, &mut tree, "Discard and start over");
    let text = tree.text_of(0);
    assert!(
        !text.contains("was rejected. Discard it"),
        "discard kept rejected notice: {text:?}"
    );
    assert!(
        !text.contains("cancellation rejected"),
        "discard kept cancel error: {text:?}"
    );
    assert!(
        text.contains("Cancel entire booking"),
        "discard lost the booking actions: {text:?}"
    );
    assert_eq!(hits(&probe, "cancel_booking"), 1);
}

#[test]
fn manage_action_cancel_unavailable_recovers() {
    let mut fake = Fake::sample();
    fake.managed.purchases.settle_existing = true;
    fake.cancel_fail = Some(BookingError::Unavailable(
        "cancellation outcome unknown".to_owned(),
    ));
    let (_, tree) = drive_cancel(fake);
    let text = tree.text_of(0);
    assert!(
        text.contains("cancellation outcome unknown"),
        "missing cancel error: {text:?}"
    );
    assert!(
        text.contains(
            "The result of your original cancellation is uncertain. Recover it before making other changes."
        ),
        "missing uncertain notice: {text:?}"
    );
    assert!(
        text.contains("Recover original cancellation"),
        "missing recover action: {text:?}"
    );
    assert!(
        !text.contains("Discard and start over"),
        "uncertain error offered discard: {text:?}"
    );
    assert!(
        !text.contains("was rejected. Discard it"),
        "uncertain error shown as rejected: {text:?}"
    );
}

fn fill_field(dom: &mut VirtualDom, tree: &mut Tree, html_id: &str, value: &str) {
    let id = tree.field_id(html_id);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
    settle_tree(dom, tree);
}

#[test]
fn manage_clear_switch_final_dom_denies_and_recovers() {
    install_converter();
    let gate = Arc::new(AtomicBool::new(false));
    let fake = Fake::sample();
    let probe = fake.probe.clone();
    let recover_calls = fake.recover_calls.clone();
    let switch_props = ManageSwitchProps {
        port: Port(Arc::new(fake)),
        gate: gate.clone(),
    };
    let mut dom = VirtualDom::new_with_props(manage_clear_root, switch_props);
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle_tree(&mut dom, &mut tree);
    let authorized = tree.text_of(0);
    assert!(
        authorized.contains("Deluxe Sea View"),
        "authorized room missing: {authorized:?}"
    );
    assert!(
        authorized.contains("ada@example.com"),
        "authorized guest missing: {authorized:?}"
    );
    assert!(
        authorized.contains("invoice"),
        "authorized document missing: {authorized:?}"
    );
    let manage_calls = hits(&probe, "manage");
    assert!(manage_calls > 0, "authorized manage fetch was not probed");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    settle_tree(&mut dom, &mut tree);
    let denied = tree.text_of(0);
    for needle in [
        "Link not valid",
        "no longer valid",
        "Find your booking",
        "Confirmation number",
        "Booking email",
        "Email a private link",
    ] {
        assert!(
            denied.contains(needle),
            "missing {needle:?} in final denied DOM: {denied:?}"
        );
    }
    for stale in [
        "Deluxe Sea View",
        "Change selected rooms",
        "Cancel selected rooms",
        "Refresh booking",
        "ada@example.com",
        "invoice",
        "2026-10-28",
        "BKG-1",
        "3,000.00 THB",
        "Refunds",
        "Booking history",
    ] {
        assert!(
            !denied.contains(stale),
            "stale {stale:?} in final denied DOM: {denied:?}"
        );
    }
    assert_eq!(hits(&probe, "manage"), manage_calls);
    fill_field(&mut dom, &mut tree, "bk-rc-number", "BKG-1");
    fill_field(&mut dom, &mut tree, "bk-rc-email", "ada@example.com");
    tap(&mut dom, &mut tree, "Email a private link");
    settle_tree(&mut dom, &mut tree);
    let recovered = tree.text_of(0);
    assert!(
        recovered.contains(RECOVERY_MESSAGE),
        "missing recovery confirmation in final DOM: {recovered:?}"
    );
    assert_eq!(recover_calls.load(Ordering::SeqCst), 1);
    for stale in ["Deluxe Sea View", "invoice", "2026-10-28"] {
        assert!(
            !recovered.contains(stale),
            "stale {stale:?} after recovery: {recovered:?}"
        );
    }
}

#[test]
fn manage_unavailable_failure_final_dom_shows_error_retry_and_recover() {
    install_converter();
    let fake = Fake::failing(BookingError::Unavailable(
        "booking service unavailable".to_owned(),
    ));
    let mut dom = VirtualDom::new_with_props(manage_root, props(fake, "mgmt-1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle_tree(&mut dom, &mut tree);
    let text = tree.text_of(0);
    assert!(
        text.contains("booking service unavailable"),
        "missing load failure: {text:?}"
    );
    assert!(text.contains("Try again"), "missing retry: {text:?}");
    assert!(
        text.contains("Find your booking"),
        "missing recover panel: {text:?}"
    );
    assert!(
        text.contains("Email a private link"),
        "missing recovery action: {text:?}"
    );
    for stale in [
        "Deluxe Sea View",
        "Change selected rooms",
        "ada@example.com",
        "invoice",
        "BKG-1",
    ] {
        assert!(
            !text.contains(stale),
            "stale {stale:?} in failure DOM: {text:?}"
        );
    }
}

#[test]
fn document_record_switch_to_denied_token_drops_stale_and_restores() {
    install_converter();
    let gate = Arc::new(AtomicBool::new(false));
    let fake = Fake::sample();
    let probe = fake.probe.clone();
    let switch_props = ManageSwitchProps {
        port: Port(Arc::new(fake)),
        gate: gate.clone(),
    };
    let mut dom = VirtualDom::new_with_props(document_switch_root, switch_props);
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle_tree(&mut dom, &mut tree);
    let allowed = tree.text_of(0);
    assert!(
        allowed.contains("PMS-doc-1"),
        "authorized document missing: {allowed:?}"
    );
    assert!(
        allowed.contains("Download document"),
        "authorized download missing: {allowed:?}"
    );
    assert!(
        allowed.contains("Room Deluxe"),
        "authorized entry missing: {allowed:?}"
    );
    let document_calls = hits(&probe, "document");
    assert!(document_calls > 0, "authorized document fetch was not probed");
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    settle_tree(&mut dom, &mut tree);
    let denied = tree.text_of(0);
    assert!(
        denied.contains("Link not valid"),
        "missing denied response: {denied:?}"
    );
    assert!(
        denied.contains("no longer valid"),
        "missing denied detail: {denied:?}"
    );
    for stale in [
        "PMS-doc-1",
        "Download document",
        "Room Deluxe",
        "Ada Lovelace",
        "Guest account",
        "3,000.00 THB",
    ] {
        assert!(
            !denied.contains(stale),
            "stale {stale:?} in denied DOM: {denied:?}"
        );
    }
    let denied_calls = hits(&probe, "document");
    assert!(
        denied_calls > document_calls,
        "token switch did not refetch the denied document"
    );
    tap(&mut dom, &mut tree, "Try again");
    let retried = tree.text_of(0);
    assert!(
        retried.contains("Link not valid"),
        "retry changed denied response: {retried:?}"
    );
    for stale in ["PMS-doc-1", "Download document", "Room Deluxe"] {
        assert!(
            !retried.contains(stale),
            "stale {stale:?} after denied retry: {retried:?}"
        );
    }
    assert!(
        hits(&probe, "document") > denied_calls,
        "denied retry did not refetch the denied document"
    );
    for action in [
        "quote",
        "reserve",
        "change_quote",
        "change_confirm",
        "cancel_booking",
    ] {
        assert_eq!(hits(&probe, action), 0, "unexpected action {action:?}");
    }
    gate.store(false, Ordering::Relaxed);
    dom.mark_all_dirty();
    settle_tree(&mut dom, &mut tree);
    let restored = tree.text_of(0);
    assert!(
        restored.contains("PMS-doc-1"),
        "restored document missing: {restored:?}"
    );
    assert!(
        restored.contains("Download document"),
        "restored download missing: {restored:?}"
    );
    assert!(
        restored.contains("Room Deluxe"),
        "restored entry missing: {restored:?}"
    );
    assert!(
        !restored.contains("Link not valid"),
        "denied response survived restore: {restored:?}"
    );
}

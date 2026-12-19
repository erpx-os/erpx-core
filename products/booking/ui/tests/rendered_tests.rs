use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_booking_product_ui::port::{
    BookingError, BookingPort, ChangeItem, ChangeKind, ChangeQuote, ChangeReceipt, DocumentEntry,
    DocumentRow, EditRoom, Fut, GuestDocument, HistoryRow, Hotel, HotelImage,
    HotelRecord as HotelRecordData, ManageRate, ManagedBooking, ManagedRoom, Night, PaymentStatus,
    PendingChange, Purchases, Quote, QuoteGrant, QuoteLine, Receipt, RefundRow, ReserveIn,
    RoomChoice,
    RoomContent, SearchInput, RECOVERY_MESSAGE,
};
use erpx_booking_product_ui::screens::{
    DocumentRecord, HotelList, HotelRecord, ManageRecord, PaymentRecord, RecoverRecord,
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

#[derive(Clone)]
struct Fake {
    hotels: Vec<Hotel>,
    record: HotelRecordData,
    payment: PaymentStatus,
    managed: ManagedBooking,
    document: GuestDocument,
    fail: Option<BookingError>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            hotels: vec![sample_hotel("hotel-1"), sample_hotel("hotel-2")],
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
        }
    }

    fn failing(error: BookingError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }
}

impl BookingPort for Fake {
    fn catalog<'a>(&'a self) -> Fut<'a, Vec<Hotel>> {
        let hotels = self.hotels.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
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
        let found = (self.record.hotel.id == property_id).then(|| self.record.clone());
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn payment_status<'a>(
        &'a self,
        attempt: &'a str,
        property_id: Option<&'a str>,
    ) -> Fut<'a, Option<PaymentStatus>> {
        let found = (self.payment.attempt_token == attempt
            && property_id.is_none_or(|want| want == self.payment.hotel_id))
        .then(|| self.payment.clone());
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn manage<'a>(&'a self, token: &'a str) -> Fut<'a, ManagedBooking> {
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
        let fail = self.fail.clone();
        Box::pin(async move {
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
                expires_at: 1793500000,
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
        let found = (token == "mgmt-1").then(|| ChangeReceipt {
            id: booking_id.to_owned(),
            number: booking_number.to_owned(),
            state: "confirmed".to_owned(),
            checkout_url: None,
            attempt_token: None,
            expires_at: None,
        });
        let fail = self.fail.clone();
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
        let fail = self.fail.clone();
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

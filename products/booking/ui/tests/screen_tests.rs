use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_booking_product_ui::port::{
    BookingError, BookingPort, ChangeItem, ChangeKind, ChangeQuote, ChangeReceipt, DocumentEntry,
    DocumentRow, EditRoom, Fut, Guest, GuestDocument, Hotel, HotelImage, HotelRecord,
    HistoryRow, HttpBookingPort, ManageRate, ManagedBooking, ManagedRoom, Night, PaymentStatus,
    PendingChange, Purchases, RECOVERY_MESSAGE, Quote, QuoteGrant, QuoteLine, Receipt, RefundRow,
    ReserveIn, RoomChoice, RoomContent, SearchInput, plus_days, reserve_key, uuid_key,
    valid_checkout_url, valid_origin,
};
use erpx_booking_product_ui::screens::{
    AttemptParam, Pick, Sel, View, access_key, add_sel, attempt_param, auto_poll, can_cancel_all,
    catalog_denied, check_edit_bounds, child_ages_of, clear_on_reject, content_line, definitive,
    directory_manage_href, doc_date, drop_sel, edit_of, entry_row, error_line, find_hotel,
    guest_brand_href, guest_manage_href, guest_of, guest_slug, hash_clears_token, hash_token,
    hash_without_token, history_row, hotel_line, hotel_rows, manage_href, manage_token, media_href,
    money, nights_total, offer_row, pay_note, pay_title, pending_attempt, pick_hotel, pin_ok,
    policy_line, polls, purchase_label, proposal_expired, query_attempt, quote_fits, recover_of,
    refund_label, reserve_discard, retryable, room_content_of, room_of, room_row, search_of,
    sel_label, sel_qty, sel_rooms, show_history, show_record, show_search, submit_ok, view,
    write_revoked,
};
use erpx_client::{Transport, TransportResponse};
use serde_json::{Value, json};

const KEY: &str = "01234567-89ab-4def-a123-456789abcdef";

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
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
    reply: Arc<Result<(u16, String), String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            String::new(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "POST".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "PATCH".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }
}

const BLOCKED_CONTEXT: [&str; 23] = [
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
];

fn stale_headers() -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = BLOCKED_CONTEXT
        .iter()
        .map(|name| ((*name).to_owned(), "stale".to_owned()))
        .collect();
    headers.push(("X-ErPx-CoNtExT-ReCoRd".to_owned(), "stale-record".to_owned()));
    headers.push(("cookie".to_owned(), "session=abc".to_owned()));
    headers.push(("authorization".to_owned(), "Bearer stale".to_owned()));
    headers.push(("origin".to_owned(), "https://evil.example".to_owned()));
    headers.push(("content-type".to_owned(), "text/plain".to_owned()));
    headers.push(("idempotency-key".to_owned(), "stale-key".to_owned()));
    headers.push(("x-custom".to_owned(), "keep".to_owned()));
    headers
}

fn port(rec: Rec) -> HttpBookingPort<Rec> {
    HttpBookingPort::new(
        "https://acme.example",
        "acme",
        "https://acme.example",
        stale_headers(),
        rec,
    )
    .expect("port")
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn assert_public_headers(headers: &[(String, String)]) {
    assert_eq!(header(headers, "cookie"), None);
    for name in BLOCKED_CONTEXT {
        assert_eq!(header(headers, name), None, "{name}");
    }
    assert_eq!(header(headers, "x-custom"), Some("keep"));
    assert_eq!(header(headers, "accept"), Some("application/json"));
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

fn hotel_json(id: &str) -> Value {
    json!({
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
        "images": [{"publicationId": "img-1", "alt": "Front"}],
        "roomContent": [{"typeId": "deluxe", "description": "Sea view", "images": []}]
    })
}

fn quote_json(property_id: &str) -> Value {
    json!({
        "propertyId": property_id,
        "currency": "THB",
        "total": 300000,
        "dueNow": 300000,
        "dueAtHotel": 0,
        "policy": {"text": "Free cancellation"},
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

fn err_body(code: &str, message: &str) -> String {
    json!({"error": {"code": code, "message": message}}).to_string()
}

fn data_body(data: Value) -> String {
    json!({"data": data}).to_string()
}

#[test]
fn http_catalog_request_shape_and_parse() {
    let rec = Rec::new(
        200,
        &data_body(json!([hotel_json("hotel-1"), hotel_json("hotel-2")])),
    );
    let found = run(port(rec.clone()).catalog()).expect("catalog read");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].id, "hotel-1");
    assert_eq!(found[0].name, "Hotel One");
    assert_eq!(found[0].check_in, "14:00");
    assert_eq!(found[0].images.len(), 1);
    assert_eq!(found[0].images[0].publication_id, "img-1");
    assert_eq!(found[0].rooms[0].type_id, "deluxe");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/catalog"
    );
    assert_public_headers(&calls[0].2);
    assert_eq!(header(&calls[0].2, "authorization"), None);
    assert_eq!(header(&calls[0].2, "origin"), None);
}

#[test]
fn http_catalog_denied_transport_and_malformed_are_errors() {
    let denied = Rec::new(
        403,
        &err_body("ORIGIN_FORBIDDEN", "Use the booking website"),
    );
    assert_eq!(run(port(denied).catalog()), Err(BookingError::Unauthorized));
    let down = Rec::down("connection refused");
    assert_eq!(
        run(port(down).catalog()),
        Err(BookingError::Unavailable("connection refused".to_owned()))
    );
    let mut broken = hotel_json("hotel-1");
    broken.as_object_mut().expect("object").remove("name");
    let malformed = Rec::new(200, &data_body(json!([broken])));
    assert_eq!(
        run(port(malformed).catalog()),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
    let missing = Rec::new(404, &err_body("NOT_FOUND", "Not found."));
    assert_eq!(run(port(missing).catalog()), Err(BookingError::NotFound));
}

#[test]
fn http_get_hotel_posts_property_scoped_availability() {
    let body =
        data_body(json!([{"hotel": hotel_json("hotel-1"), "offers": [quote_json("hotel-1")]}]));
    let rec = Rec::new(200, &body);
    let found = run(port(rec.clone()).get_hotel(&search(), "hotel-1"))
        .expect("hotel read")
        .expect("hotel record");
    assert_eq!(found.hotel.id, "hotel-1");
    assert_eq!(found.hotel.name, "Hotel One");
    assert_eq!(found.offers.len(), 1);
    assert_eq!(found.offers[0].total, 300000);
    assert_eq!(found.offers[0].lines[0].room_name, "Deluxe Sea View");
    assert_eq!(found.offers[0].lines[0].nights[0].total, 300000);
    assert_eq!(
        found.offers[0].policy_text.as_deref(),
        Some("Free cancellation")
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/availability"
    );
    let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
    assert_eq!(
        sent,
        json!({
            "search": {
                "arrival": "2026-11-01",
                "departure": "2026-11-03",
                "adults": 2,
                "childAges": [7],
                "quantity": 1
            },
            "propertyId": "hotel-1"
        })
    );
    assert_public_headers(&calls[0].2);
    assert_eq!(header(&calls[0].2, "origin"), Some("https://acme.example"));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "authorization"), None);
}

#[test]
fn http_get_hotel_unknown_property_is_none() {
    let rec = Rec::new(200, &data_body(json!([])));
    assert_eq!(
        run(port(rec.clone()).get_hotel(&search(), "hotel-9")).expect("hotel read"),
        None
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_hotel_mismatched_or_duplicate_groups_are_unavailable() {
    let wrong = data_body(json!([{"hotel": hotel_json("hotel-2"), "offers": []}]));
    let rec = Rec::new(200, &wrong);
    assert_eq!(
        run(port(rec).get_hotel(&search(), "hotel-1")),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
    let twice = data_body(json!([
        {"hotel": hotel_json("hotel-1"), "offers": []},
        {"hotel": hotel_json("hotel-1"), "offers": []}
    ]));
    let rec = Rec::new(200, &twice);
    assert_eq!(
        run(port(rec).get_hotel(&search(), "hotel-1")),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
}

#[test]
fn http_get_hotel_denied_and_transport_are_errors() {
    let denied = Rec::new(
        403,
        &err_body("ORIGIN_FORBIDDEN", "Use the booking website"),
    );
    assert_eq!(
        run(port(denied).get_hotel(&search(), "hotel-1")),
        Err(BookingError::Unauthorized)
    );
    let down = Rec::down("dns failure");
    assert_eq!(
        run(port(down).get_hotel(&search(), "hotel-1")),
        Err(BookingError::Unavailable("dns failure".to_owned()))
    );
    let soon = Rec::new(
        404,
        &err_body(
            "BOOKING_COMING_SOON",
            "Online booking is not available in the pilot",
        ),
    );
    assert_eq!(
        run(port(soon).get_hotel(&search(), "hotel-1")),
        Err(BookingError::NotFound)
    );
}

#[test]
fn http_get_hotel_validation_stays_local() {
    let rec = Rec::new(200, &data_body(json!([])));
    let p = port(rec.clone());
    let mut bad_search = search();
    bad_search.departure = "2026-11-01".to_owned();
    assert!(matches!(
        run(p.get_hotel(&bad_search, "hotel-1")),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.get_hotel(&search(), "")),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.get_hotel(&search(), "has space")),
        Err(BookingError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

fn payment_json(checkout: Value, management: Value) -> Value {
    json!({
        "id": "res-1",
        "number": "BKG-1",
        "hotel": {"id": "hotel-1", "name": "Hotel One", "address": "1 Beach Road", "contactEmail": "stay@hotel.example", "contactPhone": "+66 2 000 0000"},
        "guest": {"name": "Ada", "email": "ada@example.com"},
        "paymentState": "received",
        "currency": "THB",
        "state": "confirmed",
        "refundState": null,
        "checkoutUrl": checkout,
        "attemptToken": "pay-1.sig",
        "expiresAt": 1793400000,
        "managementToken": management
    })
}

#[test]
fn http_payment_status_by_attempt_request_and_parse() {
    let rec = Rec::new(200, &data_body(payment_json(Value::Null, json!("mgmt-1"))));
    let found = run(port(rec.clone()).payment_status("pay-1.sig", Some("hotel-1")))
        .expect("payment read")
        .expect("payment record");
    assert_eq!(found.number, "BKG-1");
    assert_eq!(found.state, "confirmed");
    assert_eq!(found.payment_state, "received");
    assert_eq!(found.hotel_id, "hotel-1");
    assert_eq!(found.checkout_url, None);
    assert_eq!(found.management_token.as_deref(), Some("mgmt-1"));
    assert_eq!(found.refund_state, None);
    assert_eq!(found.expires_at, 1793400000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/reservations?attempt=pay-1.sig"
    );
    assert_public_headers(&calls[0].2);
    assert_eq!(header(&calls[0].2, "authorization"), None);
    assert_eq!(header(&calls[0].2, "origin"), None);
}

#[test]
fn http_payment_checkout_url_and_refund_state_parse() {
    let mut data = payment_json(
        json!("https://checkout.stripe.com/c/pay/cs_1"),
        Value::Null,
    );
    data.as_object_mut()
        .expect("object")
        .insert("refundState".to_owned(), json!("requested"));
    let rec = Rec::new(200, &data_body(data));
    let found = run(port(rec).payment_status("pay-1.sig", None))
        .expect("payment read")
        .expect("payment record");
    assert_eq!(
        found.checkout_url.as_deref(),
        Some("https://checkout.stripe.com/c/pay/cs_1")
    );
    assert_eq!(found.management_token, None);
    assert_eq!(found.refund_state.as_deref(), Some("requested"));
}

#[test]
fn http_payment_not_found_code_is_none_and_mismatch_is_none() {
    let missing = Rec::new(
        404,
        &err_body("PMS_PAYMENT_NOT_FOUND", "Booking payment not found"),
    );
    assert_eq!(
        run(port(missing).payment_status("pay-1.sig", None)).expect("payment read"),
        None
    );
    let rec = Rec::new(200, &data_body(payment_json(Value::Null, json!("mgmt-1"))));
    assert_eq!(
        run(port(rec).payment_status("pay-1.sig", Some("hotel-2"))).expect("payment read"),
        None
    );
}

#[test]
fn http_payment_coming_soon_is_none_only_on_404() {
    let rec = Rec::new(
        404,
        &err_body(
            "BOOKING_COMING_SOON",
            "Online booking is not available in the pilot",
        ),
    );
    assert_eq!(
        run(port(rec.clone()).payment_status("pay-1.sig", Some("hotel-1")))
            .expect("payment read"),
        None
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/reservations?attempt=pay-1.sig"
    );
    assert_public_headers(&calls[0].2);
    assert_eq!(header(&calls[0].2, "authorization"), None);
    assert_eq!(header(&calls[0].2, "origin"), None);
    let denied = Rec::new(
        403,
        &err_body(
            "BOOKING_COMING_SOON",
            "Online booking is not available in the pilot",
        ),
    );
    assert_eq!(
        run(port(denied.clone()).payment_status("pay-1.sig", Some("hotel-1"))),
        Err(BookingError::Unauthorized)
    );
    let denied_calls = denied.calls();
    assert_eq!(denied_calls.len(), 1);
    assert_eq!(
        denied_calls[0].1,
        "https://acme.example/api/public/booking/acme/reservations?attempt=pay-1.sig"
    );
    assert_public_headers(&denied_calls[0].2);
}

#[test]
fn http_payment_denied_generic404_and_transport_are_errors() {
    let denied = Rec::new(
        401,
        &err_body("PMS_PAYMENT_TOKEN", "Invalid booking payment token"),
    );
    assert_eq!(
        run(port(denied).payment_status("pay-1.sig", None)),
        Err(BookingError::Unauthorized)
    );
    let generic = Rec::new(404, &err_body("NOT_FOUND", "Not found."));
    assert_eq!(
        run(port(generic).payment_status("pay-1.sig", None)),
        Err(BookingError::NotFound)
    );
    let down = Rec::down("timeout");
    assert_eq!(
        run(port(down).payment_status("pay-1.sig", None)),
        Err(BookingError::Unavailable("timeout".to_owned()))
    );
}

#[test]
fn http_payment_attempt_echo_mismatch_is_unavailable() {
    let mut data = payment_json(Value::Null, json!("mgmt-1"));
    data.as_object_mut()
        .expect("object")
        .insert("attemptToken".to_owned(), json!("pay-2.sig"));
    let rec = Rec::new(200, &data_body(data));
    assert_eq!(
        run(port(rec).payment_status("pay-1.sig", None)),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
}

#[test]
fn http_payment_invalid_attempt_stays_local() {
    let rec = Rec::new(200, &data_body(payment_json(Value::Null, json!("mgmt-1"))));
    let p = port(rec.clone());
    for attempt in ["", "has space", &"a".repeat(201)] {
        assert!(matches!(
            run(p.payment_status(attempt, None)),
            Err(BookingError::Invalid(_))
        ));
    }
    assert!(matches!(
        run(p.payment_status("pay-1.sig", Some(""))),
        Err(BookingError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

fn managed_json() -> Value {
    json!({
        "id": "res-1",
        "number": "BKG-1",
        "state": "confirmed",
        "version": 2,
        "hotel": {"id": "hotel-1", "name": "Hotel One", "address": "1 Beach Road", "contactEmail": "stay@hotel.example", "contactPhone": "+66 2 000 0000"},
        "guest": {"name": "Ada", "email": "ada@example.com"},
        "paymentState": "received",
        "currency": "THB",
        "total": 300000,
        "history": [{"at": 1793200000, "actor": "guest:self-service", "action": "created"}, {"at": 1793300000, "actor": "system:stripe", "action": "payment_received"}],
        "rooms": [{"id": "room-1", "typeId": "deluxe", "rateId": "flex", "roomName": "Deluxe Sea View", "arrival": "2026-11-01", "departure": "2026-11-03", "adults": 2, "childAges": [7], "state": "reserved", "nights": [{"date": "2026-11-01", "net": 100000, "service": 5000, "tax": 7000, "total": 112000}, {"date": "2026-11-02", "net": 100000, "service": 5000, "tax": 7000, "total": 112000}], "policy": {"text": "Free cancellation until 2026-10-25 12:00 (Asia/Bangkok). After this deadline, contact the hotel. Pay at the hotel."}}],
        "purchases": {"newWork": true, "settleExisting": false, "history": true},
        "editableRates": [{"id": "flex", "typeId": "deluxe", "name": "Flexible", "roomName": "Deluxe Sea View"}],
        "refundState": null,
        "refunds": [{"id": "refund-1", "amount_minor": 1000, "state": "requested", "reason": "guest"}],
        "documents": [{"id": "doc-1", "kind": "invoice", "created_at": 1793200000}],
        "dueAtHotel": 5000,
        "pendingChange": null
    })
}

#[test]
fn http_manage_by_token_request_and_parse() {
    let rec = Rec::new(200, &data_body(managed_json()));
    let found = run(port(rec.clone()).manage("mgmt-1")).expect("manage read");
    assert_eq!(found.number, "BKG-1");
    assert_eq!(found.hotel_name, "Hotel One");
    assert_eq!(found.guest_email, "ada@example.com");
    assert_eq!(found.total, 300000);
    assert_eq!(found.rooms[0].room_name, "Deluxe Sea View");
    assert_eq!(found.rooms[0].type_id, "deluxe");
    assert_eq!(found.rooms[0].rate_id, "flex");
    assert_eq!(found.rooms[0].adults, 2);
    assert_eq!(found.rooms[0].child_ages, vec![7]);
    assert!(found.purchases.new_work);
    assert!(!found.purchases.settle_existing);
    assert!(found.purchases.history);
    assert_eq!(found.editable_rates[0].id, "flex");
    assert_eq!(found.refunds[0].amount_minor, 1000);
    assert_eq!(found.documents[0].id, "doc-1");
    assert_eq!(found.documents[0].created_at, 1793200000);
    assert_eq!(found.due_at_hotel, 5000);
    assert_eq!(found.version, 2);
    assert_eq!(found.pending_change, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/manage"
    );
    assert_eq!(calls[0].3, "{}");
    assert_public_headers(&calls[0].2);
    assert_eq!(header(&calls[0].2, "authorization"), Some("Bearer mgmt-1"));
    assert_eq!(header(&calls[0].2, "origin"), Some("https://acme.example"));
}

#[test]
fn http_manage_pending_change_parses() {
    let mut data = managed_json();
    data.as_object_mut().expect("object").insert(
        "pendingChange".to_owned(),
        json!({"attemptToken": "change-1.sig", "expiresAt": 1793500000}),
    );
    let rec = Rec::new(200, &data_body(data));
    let found = run(port(rec).manage("mgmt-1")).expect("manage read");
    let pending = found.pending_change.expect("pending change");
    assert_eq!(pending.attempt_token, "change-1.sig");
    assert_eq!(pending.expires_at, 1793500000);
}

#[test]
fn http_manage_history_room_nights_policy_and_hotel_parse() {
    let rec = Rec::new(200, &data_body(managed_json()));
    let found = run(port(rec).manage("mgmt-1")).expect("manage read");
    assert_eq!(found.hotel_address, "1 Beach Road");
    assert_eq!(found.hotel_email, "stay@hotel.example");
    assert_eq!(found.hotel_phone, "+66 2 000 0000");
    assert_eq!(hotel_line(&found), "1 Beach Road · +66 2 000 0000");
    assert_eq!(found.history.len(), 2);
    assert_eq!(found.history[0].at, 1793200000);
    assert_eq!(found.history[0].action, "created");
    assert_eq!(found.history[1].action, "payment_received");
    let row = history_row(&found.history[1]);
    assert_eq!(row.title, "payment_received");
    assert_eq!(row.sub, "1793300000");
    assert_eq!(found.rooms[0].nights.len(), 2);
    assert_eq!(found.rooms[0].nights[0].total, 112000);
    assert_eq!(nights_total(&found.rooms[0]), 224000);
    assert_eq!(
        found.rooms[0].policy_text.as_deref(),
        Some(
            "Free cancellation until 2026-10-25 12:00 (Asia/Bangkok). After this deadline, contact the hotel. Pay at the hotel."
        )
    );
    assert!(policy_line(&found.rooms[0]).starts_with("Free cancellation"));
    assert!(show_history(&found));
}

#[test]
fn http_manage_malformed_history_nights_policy_are_unavailable() {
    let bad_response = BookingError::Unavailable("invalid booking response".to_owned());
    let mut no_history = managed_json();
    no_history
        .as_object_mut()
        .expect("object")
        .remove("history");
    let mut blank_action = managed_json();
    blank_action["history"][0]["action"] = json!("");
    let mut no_nights = managed_json();
    no_nights["rooms"][0]
        .as_object_mut()
        .expect("room")
        .remove("nights");
    let mut negative_night = managed_json();
    negative_night["rooms"][0]["nights"][0]["total"] = json!(-1);
    let mut string_policy = managed_json();
    string_policy["rooms"][0]["policy"] = json!("terms");
    let mut no_hotel_email = managed_json();
    no_hotel_email["hotel"]
        .as_object_mut()
        .expect("hotel")
        .remove("contactEmail");
    for data in [
        no_history,
        blank_action,
        no_nights,
        negative_night,
        string_policy,
        no_hotel_email,
    ] {
        let rec = Rec::new(200, &data_body(data));
        assert_eq!(run(port(rec).manage("mgmt-1")), Err(bad_response.clone()));
    }
}

#[test]
fn manage_gate_helpers_follow_flags() {
    let mut booking = Mock::sample().managed;
    assert!(show_history(&booking));
    booking.purchases.history = false;
    assert!(!show_history(&booking));
    booking.purchases.history = true;
    booking.history.clear();
    assert!(!show_history(&booking));
    assert_eq!(pending_attempt(&booking), None);
    booking.pending_change = Some(PendingChange {
        attempt_token: "pay-1.sig".to_owned(),
        expires_at: 1793500000,
    });
    assert_eq!(pending_attempt(&booking), Some("pay-1.sig"));
    booking.pending_change = Some(PendingChange {
        attempt_token: String::new(),
        expires_at: 1793500000,
    });
    assert_eq!(pending_attempt(&booking), None);
    let mut room = Mock::sample().managed.rooms[0].clone();
    assert_eq!(nights_total(&room), 224000);
    room.nights.clear();
    assert_eq!(nights_total(&room), 0);
    assert_eq!(policy_line(&room), "Pay at the hotel.");
    room.policy_text = Some("  ".to_owned());
    assert_eq!(policy_line(&room), "Contact the hotel for booking terms");
    room.policy_text = None;
    assert_eq!(policy_line(&room), "Contact the hotel for booking terms");
    let mut bare = Mock::sample().managed;
    bare.hotel_address.clear();
    bare.hotel_phone.clear();
    assert_eq!(hotel_line(&bare), "");
    assert_eq!(bare.hotel_email, "stay@hotel.example");
}

#[test]
fn http_manage_then_pending_payment_poll_sequence() {
    let mut managed = managed_json();
    managed["pendingChange"] = json!({"attemptToken": "pay-1.sig", "expiresAt": 1793500000});
    let seq = Seq::new(vec![
        (200, data_body(managed)),
        (
            200,
            data_body(payment_json(
                json!("https://checkout.stripe.com/c/pay/cs_1"),
                Value::Null,
            )),
        ),
    ]);
    let p = HttpBookingPort::new(
        "https://acme.example",
        "acme",
        "https://acme.example",
        stale_headers(),
        seq.clone(),
    )
    .expect("port");
    let found = run(p.manage("mgmt-1")).expect("manage read");
    assert_eq!(pending_attempt(&found), Some("pay-1.sig"));
    let attempt = pending_attempt(&found).expect("pending attempt").to_owned();
    let status = run(p.payment_status(&attempt, Some(&found.hotel_id)))
        .expect("payment poll")
        .expect("payment record");
    assert_eq!(status.state, "confirmed");
    assert_eq!(
        status.checkout_url.as_deref(),
        Some("https://checkout.stripe.com/c/pay/cs_1")
    );
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "POST");
    assert!(calls[0].1.ends_with("/manage"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "https://acme.example/api/public/booking/acme/reservations?attempt=pay-1.sig"
    );
    assert_eq!(header(&calls[1].2, "authorization"), None);
}

#[test]
fn http_manage_denied_malformed_and_transport_are_errors() {
    let denied = Rec::new(
        401,
        &err_body("PMS_LINK_EXPIRED", "Request a new booking access link"),
    );
    assert_eq!(
        run(port(denied).manage("mgmt-1")),
        Err(BookingError::Unauthorized)
    );
    let mut broken = managed_json();
    broken.as_object_mut().expect("object").remove("documents");
    let malformed = Rec::new(200, &data_body(broken));
    assert_eq!(
        run(port(malformed).manage("mgmt-1")),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
    let down = Rec::down("reset");
    assert_eq!(
        run(port(down).manage("mgmt-1")),
        Err(BookingError::Unavailable("reset".to_owned()))
    );
    let rec = Rec::new(200, &data_body(managed_json()));
    let p = port(rec.clone());
    assert!(matches!(run(p.manage("")), Err(BookingError::Invalid(_))));
    assert!(matches!(
        run(p.manage("has space")),
        Err(BookingError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

fn document_json() -> Value {
    json!({
        "number": "PMS-doc-1",
        "kind": "invoice",
        "issuedAt": 1793200000,
        "date": "2026-11-01",
        "hotel": "Hotel One",
        "currency": "THB",
        "guest": "Ada",
        "guestAccount": "Ada Lovelace",
        "amount": 300000,
        "dueAtIssue": 0,
        "entries": [
            {"date": "2026-11-01", "description": "Room Deluxe", "net": 250000, "service": 15000, "tax": 35000, "total": 300000}
        ]
    })
}

#[test]
fn http_document_by_id_request_and_parse() {
    let rec = Rec::new(200, &data_body(document_json()));
    let found = run(port(rec.clone()).document("mgmt-1", "doc-1"))
        .expect("document read")
        .expect("document record");
    assert_eq!(found.number, "PMS-doc-1");
    assert_eq!(found.kind, "invoice");
    assert_eq!(found.issued_at, 1793200000);
    assert_eq!(found.hotel, "Hotel One");
    assert_eq!(found.amount, 300000);
    assert_eq!(found.entries[0].description, "Room Deluxe");
    assert_eq!(found.entries[0].total, 300000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/document"
    );
    let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
    assert_eq!(sent, json!({"id": "doc-1"}));
    assert_eq!(header(&calls[0].2, "authorization"), Some("Bearer mgmt-1"));
    assert_eq!(header(&calls[0].2, "origin"), Some("https://acme.example"));
}

#[test]
fn http_document_not_found_denied_and_local_validation() {
    let missing = Rec::new(
        404,
        &err_body(
            "PMS_DOCUMENT_NOT_FOUND",
            "Document not found for this booking",
        ),
    );
    assert_eq!(
        run(port(missing).document("mgmt-1", "doc-9")).expect("document read"),
        None
    );
    let denied = Rec::new(
        401,
        &err_body("PMS_LINK_EXPIRED", "Request a new booking access link"),
    );
    assert_eq!(
        run(port(denied).document("mgmt-1", "doc-1")),
        Err(BookingError::Unauthorized)
    );
    let down = Rec::down("offline");
    assert_eq!(
        run(port(down).document("mgmt-1", "doc-1")),
        Err(BookingError::Unavailable("offline".to_owned()))
    );
    let rec = Rec::new(200, &data_body(document_json()));
    let p = port(rec.clone());
    assert!(matches!(
        run(p.document("mgmt-1", "")),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.document("", "doc-1")),
        Err(BookingError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_constructor_rejects_bad_inputs_before_transport() {
    let rec = Rec::new(200, "{}");
    assert!(matches!(
        HttpBookingPort::new("", "acme", "https://acme.example", vec![], rec.clone()),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        HttpBookingPort::new(
            "https://acme.example",
            "",
            "https://acme.example",
            vec![],
            rec.clone()
        ),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        HttpBookingPort::new(
            "https://acme.example",
            "acme",
            "http://acme.example",
            vec![],
            rec.clone()
        ),
        Err(BookingError::Invalid(_))
    ));
    for origin in [
        "https://acme.evil.example",
        "https://acme.evil.example.test",
    ] {
        assert!(
            matches!(
                HttpBookingPort::new(
                    "https://acme.example",
                    "acme",
                    origin,
                    vec![],
                    rec.clone()
                ),
                Err(BookingError::Invalid(_))
            ),
            "{origin}"
        );
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_directory_windows_scope_paths_and_strip_stale_context() {
    let rec = Rec::new(
        200,
        &data_body(json!([hotel_json("hotel-1"), hotel_json("hotel-2")])),
    );
    let found = run(
        port(rec.clone())
            .with_directory_slugs(vec!["globex".to_owned(), "acme".to_owned()])
            .directory(),
    )
    .expect("directory read");
    assert_eq!(found.len(), 4);
    assert_eq!(found[0].slug, "acme");
    assert_eq!(found[0].id, "hotel-1");
    assert_eq!(found[3].slug, "globex");
    assert_eq!(found[3].id, "hotel-2");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/globex/catalog"
    );
    assert_eq!(
        calls[1].1,
        "https://acme.example/api/public/booking/acme/catalog"
    );
    for call in &calls {
        assert_eq!(call.0, "GET");
        assert_public_headers(&call.2);
        assert_eq!(header(&call.2, "authorization"), None);
        assert_eq!(header(&call.2, "origin"), None);
    }
}

#[test]
fn http_directory_invalid_window_makes_zero_requests() {
    for slugs in [
        vec![""],
        vec!["has space"],
        vec!["acme", "has space"],
        vec!["acme", ""],
    ] {
        let rec = Rec::new(200, &data_body(json!([hotel_json("hotel-1")])));
        let p = port(rec.clone()).with_directory_slugs(
            slugs.iter().map(|slug| (*slug).to_owned()).collect(),
        );
        assert!(matches!(
            run(p.directory()),
            Err(BookingError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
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

struct Mock {
    hotels: Vec<Hotel>,
    record: HotelRecord,
    payment: PaymentStatus,
    managed: ManagedBooking,
    document: GuestDocument,
    fail: Option<BookingError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            hotels: vec![sample_hotel("hotel-1"), sample_hotel("hotel-2")],
            record: HotelRecord {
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
                    created_at: 1793200000,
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
}

impl BookingPort for Mock {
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
    ) -> Fut<'a, Option<HotelRecord>> {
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
        let grant = (self.record.hotel.id == property_id).then(|| {
            QuoteGrant {
                token: "quote-1.sig".to_owned(),
                quote: sample_quote(),
            }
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
fn mock_catalog_list_then_hotel_record_selection() {
    let mock = Mock::sample();
    let hotels = run(mock.catalog()).expect("catalog");
    let rows = hotel_rows(&hotels);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Hotel One");
    assert_eq!(rows[0].sub, "1 Beach Road · Asia/Bangkok");
    assert_eq!(
        pick_hotel(&hotels, "hotel-1"),
        Pick::Show("hotel-1".to_owned())
    );
    assert_eq!(
        pick_hotel(&hotels, "gone"),
        Pick::Missing("gone".to_owned())
    );
    assert!(find_hotel(&hotels, "hotel-2").is_some());
    let found = run(mock.get_hotel(&search(), "hotel-1"))
        .expect("hotel read")
        .expect("hotel record");
    assert_eq!(found.hotel.id, "hotel-1");
    let offer = offer_row(&found.offers[0]);
    assert_eq!(offer.title, "Deluxe Sea View");
    assert_eq!(offer.amount, "3,000.00 THB");
    assert!(
        run(mock.get_hotel(&search(), "gone"))
            .expect("missing read")
            .is_none()
    );
    assert!(hotel_rows(&[]).is_empty());
}

#[test]
fn mock_payment_manage_and_document_records() {
    let mock = Mock::sample();
    let payment = run(mock.payment_status("pay-1.sig", Some("hotel-1")))
        .expect("payment read")
        .expect("payment record");
    assert_eq!(payment.number, "BKG-1");
    assert!(
        run(mock.payment_status("pay-1.sig", Some("hotel-2")))
            .expect("payment read")
            .is_none()
    );
    let managed = run(mock.manage("mgmt-1")).expect("manage read");
    let room = room_row(&managed.rooms[0]);
    assert_eq!(room.title, "Deluxe Sea View");
    assert_eq!(room.sub, "2026-11-01 · 2026-11-03 · reserved");
    assert_eq!(managed.documents[0].id, "doc-1");
    let document = run(mock.document("mgmt-1", "doc-1"))
        .expect("document read")
        .expect("document record");
    let entry = entry_row(&document.entries[0]);
    assert_eq!(entry.title, "Room Deluxe");
    assert_eq!(entry.amount, "3,000.00");
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(BookingError::Unavailable("down".to_owned()));
    assert_eq!(
        run(mock.catalog()),
        Err(BookingError::Unavailable("down".to_owned()))
    );
    assert_eq!(
        run(mock.get_hotel(&search(), "hotel-1")),
        Err(BookingError::Unavailable("down".to_owned()))
    );
}

#[test]
fn error_lines_and_retry_flags() {
    assert_eq!(
        error_line(&BookingError::Unauthorized),
        "This link is no longer valid. Request a new booking link, then try again."
    );
    assert!(retryable(&BookingError::Unauthorized));
    assert_eq!(
        error_line(&BookingError::NotFound),
        "That booking record was not found."
    );
    assert!(!retryable(&BookingError::NotFound));
    assert_eq!(
        error_line(&BookingError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&BookingError::Unavailable("down".to_owned())));
    assert_eq!(error_line(&BookingError::Invalid("bad".to_owned())), "bad");
    assert!(!retryable(&BookingError::Invalid("bad".to_owned())));
    assert_eq!(
        error_line(&BookingError::Conflict("changed".to_owned())),
        "changed"
    );
    assert!(!retryable(&BookingError::Conflict("changed".to_owned())));
}

#[test]
fn money_formats_minor_units() {
    assert_eq!(money(300000, "THB"), "3,000.00 THB");
    assert_eq!(money(5, ""), "0.05");
    assert_eq!(money(-5000, "THB"), "-50.00 THB");
    assert_eq!(money(0, "THB"), "0.00 THB");
}

fn room_choice() -> RoomChoice {
    RoomChoice {
        type_id: "deluxe".to_owned(),
        rate_id: "flex".to_owned(),
        arrival: "2026-11-01".to_owned(),
        departure: "2026-11-03".to_owned(),
        adults: 2,
        child_ages: vec![7],
        quantity: 1,
    }
}

fn reserve_in() -> ReserveIn {
    ReserveIn {
        property_id: "hotel-1".to_owned(),
        guest: Guest {
            name: " Ada ".to_owned(),
            email: " ada@example.com ".to_owned(),
            phone: " +66 1 000 ".to_owned(),
        },
        notes: "Late arrival".to_owned(),
        quote_token: "quote-1.sig".to_owned(),
    }
}

fn receipt_json() -> Value {
    json!({
        "id": "res-1",
        "number": "BKG-1",
        "version": 1,
        "state": "payment_pending",
        "hotel": {"id": "hotel-1", "name": "Hotel One", "address": "1 Beach Road", "contactEmail": "stay@hotel.example", "contactPhone": "+66 2 000 0000"},
        "guest": {"name": "Ada", "email": "ada@example.com"},
        "currency": "THB",
        "total": 300000,
        "paymentState": "pay_at_hotel",
        "managementToken": "mgmt-1",
        "attemptToken": "pay-1.sig",
        "expiresAt": 1793400000,
        "checkoutUrl": "https://checkout.stripe.com/c/pay/cs_1",
        "refundState": null
    })
}

#[test]
fn http_quote_request_shape_and_parse() {
    let body = data_body(json!({"token": "quote-1.sig", "quote": quote_json("hotel-1")}));
    let rec = Rec::new(200, &body);
    let grant = run(port(rec.clone()).quote("hotel-1", &[room_choice()])).expect("quote read");
    assert_eq!(grant.token, "quote-1.sig");
    assert_eq!(grant.quote.total, 300000);
    assert_eq!(grant.quote.property_id, "hotel-1");
    assert!(!format!("{grant:?}").contains("quote-1.sig"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/quote"
    );
    let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
    assert_eq!(
        sent,
        json!({
            "propertyId": "hotel-1",
            "rooms": [{
                "typeId": "deluxe", "rateId": "flex",
                "arrival": "2026-11-01", "departure": "2026-11-03",
                "adults": 2, "childAges": [7], "quantity": 1
            }]
        })
    );
    assert_public_headers(&calls[0].2);
    assert_eq!(header(&calls[0].2, "origin"), Some("https://acme.example"));
    assert_eq!(header(&calls[0].2, "authorization"), None);
}

#[test]
fn http_quote_mismatch_and_empty_token_are_unavailable() {
    let wrong = data_body(json!({"token": "quote-1.sig", "quote": quote_json("hotel-2")}));
    let rec = Rec::new(200, &wrong);
    assert_eq!(
        run(port(rec).quote("hotel-1", &[room_choice()])),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
    let empty = data_body(json!({"token": "", "quote": quote_json("hotel-1")}));
    let rec = Rec::new(200, &empty);
    assert_eq!(
        run(port(rec).quote("hotel-1", &[room_choice()])),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
}

#[test]
fn http_quote_denies_mismatched_lines_and_strips_stale_context() {
    let mut extra = quote_json("hotel-1");
    let line = extra["lines"][0].clone();
    extra["lines"].as_array_mut().expect("lines").push(line);
    let mut shifted = quote_json("hotel-1");
    shifted["lines"][0]["rateId"] = json!("saver");
    let seq = Seq::new(vec![
        (
            200,
            data_body(json!({"token": "quote-1.sig", "quote": extra})),
        ),
        (
            200,
            data_body(json!({"token": "quote-1.sig", "quote": shifted})),
        ),
        (
            200,
            data_body(json!({"token": "quote-1.sig", "quote": quote_json("hotel-1")})),
        ),
    ]);
    let blocked = [
        "cookie",
        "x-erpx-context-company",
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
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
        "x-erpx-context-record",
    ];
    let mut stale: Vec<(String, String)> = blocked
        .iter()
        .map(|name| ((*name).to_owned(), "stale".to_owned()))
        .collect();
    stale.push(("authorization".to_owned(), "Bearer stale".to_owned()));
    stale.push(("X-ErPx-CoNtExT-ReCoRd".to_owned(), "stale-record".to_owned()));
    stale.push(("x-custom".to_owned(), "keep".to_owned()));
    let p = HttpBookingPort::new(
        "https://acme.example",
        "acme",
        "https://acme.example",
        stale,
        seq.clone(),
    )
    .expect("port");
    let bad = BookingError::Unavailable("invalid booking response".to_owned());
    assert_eq!(run(p.quote("hotel-1", &[room_choice()])), Err(bad.clone()));
    assert_eq!(run(p.quote("hotel-1", &[room_choice()])), Err(bad));
    let grant = run(p.quote("hotel-1", &[room_choice()])).expect("matching quote");
    assert_eq!(grant.quote.lines.len(), 1);
    assert_eq!(grant.quote.lines[0].rate_id, "flex");
    let calls = seq.calls();
    assert_eq!(calls.len(), 3);
    for call in &calls {
        assert_eq!(call.0, "POST");
        assert!(call.1.ends_with("/quote"));
        for name in blocked {
            assert_eq!(header(&call.2, name), None, "{name}");
        }
        assert_eq!(header(&call.2, "authorization"), None);
        assert_eq!(header(&call.2, "x-custom"), Some("keep"));
        assert_eq!(header(&call.2, "accept"), Some("application/json"));
        assert_eq!(header(&call.2, "origin"), Some("https://acme.example"));
        assert_eq!(
            header(&call.2, "content-type"),
            Some("application/json")
        );
    }
}

#[test]
fn http_quote_validation_stays_local() {
    let rec = Rec::new(200, &data_body(json!({})));
    let p = port(rec.clone());
    assert!(matches!(
        run(p.quote("hotel-1", &[])),
        Err(BookingError::Invalid(_))
    ));
    let many: Vec<RoomChoice> = (0..11).map(|_| room_choice()).collect();
    assert!(matches!(
        run(p.quote("hotel-1", &many)),
        Err(BookingError::Invalid(_))
    ));
    let mut bad = room_choice();
    bad.adults = 0;
    assert!(matches!(
        run(p.quote("hotel-1", &[bad.clone()])),
        Err(BookingError::Invalid(_))
    ));
    bad = room_choice();
    bad.child_ages = vec![18];
    assert!(matches!(
        run(p.quote("hotel-1", &[bad.clone()])),
        Err(BookingError::Invalid(_))
    ));
    bad = room_choice();
    bad.quantity = 201;
    assert!(matches!(
        run(p.quote("hotel-1", &[bad.clone()])),
        Err(BookingError::Invalid(_))
    ));
    bad = room_choice();
    bad.departure = "2026-11-01".to_owned();
    assert!(matches!(
        run(p.quote("hotel-1", &[bad])),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.quote("", &[room_choice()])),
        Err(BookingError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_quote_total_quantity_over_twenty_stays_local() {
    let rec = Rec::new(200, &data_body(json!({})));
    let p = port(rec.clone());
    let mut single = room_choice();
    single.quantity = 21;
    assert!(matches!(
        run(p.quote("hotel-1", &[single])),
        Err(BookingError::Invalid(_))
    ));
    let mut first = room_choice();
    first.quantity = 11;
    let mut second = room_choice();
    second.quantity = 10;
    assert!(matches!(
        run(p.quote("hotel-1", &[first, second])),
        Err(BookingError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_quote_negative_amounts_are_unavailable() {
    let mutations: Vec<Box<dyn Fn(&mut Value)>> = vec![
        Box::new(|quote| {
            quote["total"] = json!(-1);
        }),
        Box::new(|quote| {
            quote["dueNow"] = json!(-1);
        }),
        Box::new(|quote| {
            quote["dueAtHotel"] = json!(-1);
        }),
        Box::new(|quote| {
            quote["lines"][0]["total"] = json!(-1);
        }),
        Box::new(|quote| {
            quote["lines"][0]["adults"] = json!(-1);
        }),
        Box::new(|quote| {
            quote["lines"][0]["quantity"] = json!(-1);
        }),
        Box::new(|quote| {
            quote["lines"][0]["childAges"] = json!([-1]);
        }),
        Box::new(|quote| {
            quote["lines"][0]["nights"][0]["tax"] = json!(-1);
        }),
    ];
    for mutate in mutations {
        let mut quote = quote_json("hotel-1");
        mutate(&mut quote);
        let body = data_body(json!({"token": "quote-1.sig", "quote": quote}));
        let rec = Rec::new(200, &body);
        assert_eq!(
            run(port(rec).quote("hotel-1", &[room_choice()])),
            Err(BookingError::Unavailable(
                "invalid booking response".to_owned()
            ))
        );
    }
}

#[test]
fn http_reserve_request_shape_and_receipt_parse() {
    let rec = Rec::new(200, &data_body(receipt_json()));
    let key = reserve_key("0123456789abcdef0123456789abcdef").expect("key");
    let receipt = run(port(rec.clone()).reserve(&reserve_in(), &key)).expect("reserve");
    assert_eq!(receipt.number, "BKG-1");
    assert_eq!(receipt.state, "payment_pending");
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.hotel_name, "Hotel One");
    assert_eq!(receipt.guest_name, "Ada");
    assert_eq!(receipt.guest_email, "ada@example.com");
    assert_eq!(
        receipt.checkout_url.as_deref(),
        Some("https://checkout.stripe.com/c/pay/cs_1")
    );
    assert_eq!(receipt.expires_at, Some(1793400000));
    let shown = format!("{receipt:?}");
    assert!(!shown.contains("mgmt-1"));
    assert!(!shown.contains("pay-1.sig"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/reservations"
    );
    let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
    assert_eq!(
        sent,
        json!({
            "propertyId": "hotel-1",
            "guest": {"name": "Ada", "email": "ada@example.com", "phone": "+66 1 000"},
            "notes": "Late arrival",
            "quoteToken": "quote-1.sig"
        })
    );
    assert_public_headers(&calls[0].2);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "origin"), Some("https://acme.example"));
    assert_eq!(header(&calls[0].2, "authorization"), None);
}

#[test]
fn http_reserve_receipt_rejections_are_unavailable() {
    let mutations: Vec<Box<dyn Fn(&mut Value)>> = vec![
        Box::new(|data| {
            data["hotel"]["id"] = json!("hotel-2");
        }),
        Box::new(|data| {
            data["currency"] = json!("USD");
        }),
        Box::new(|data| {
            data["guest"]["email"] = json!("other@example.com");
        }),
        Box::new(|data| {
            data["state"] = json!("weird");
        }),
        Box::new(|data| {
            data["version"] = json!(0);
        }),
        Box::new(|data| {
            data["checkoutUrl"] = json!("https://pay.example/checkout");
        }),
        Box::new(|data| {
            data["checkoutUrl"] = Value::Null;
        }),
        Box::new(|data| {
            data["paymentState"] = json!("unknown");
        }),
        Box::new(|data| {
            data["guest"]["name"] = json!("Bob");
        }),
        Box::new(|data| {
            data["managementToken"] = json!("");
        }),
        Box::new(|data| {
            data["total"] = json!(-1);
        }),
        Box::new(|data| {
            data["expiresAt"] = json!(0);
        }),
    ];
    for mutate in mutations {
        let mut data = receipt_json();
        mutate(&mut data);
        let rec = Rec::new(200, &data_body(data));
        assert_eq!(
            run(port(rec).reserve(&reserve_in(), KEY)),
            Err(BookingError::Unavailable(
                "invalid booking response".to_owned()
            ))
        );
    }
}

#[test]
fn http_reserve_local_validation_stays_local() {
    let rec = Rec::new(200, &data_body(receipt_json()));
    let p = port(rec.clone());
    for email in ["", "ada.example.com", "ada@@example.com", "ada@example", "a da@example.com"] {
        let mut input = reserve_in();
        input.guest.email = email.to_owned();
        assert!(
            matches!(run(p.reserve(&input, "res-key-1")), Err(BookingError::Invalid(_))),
            "email {email:?}"
        );
    }
    let mut input = reserve_in();
    input.guest.name = "  ".to_owned();
    assert!(matches!(
        run(p.reserve(&input, "res-key-1")),
        Err(BookingError::Invalid(_))
    ));
    let mut input = reserve_in();
    input.guest.phone = String::new();
    assert!(matches!(
        run(p.reserve(&input, "res-key-1")),
        Err(BookingError::Invalid(_))
    ));
    let mut input = reserve_in();
    input.notes = "x".repeat(2001);
    assert!(matches!(
        run(p.reserve(&input, "res-key-1")),
        Err(BookingError::Invalid(_))
    ));
    let mut input = reserve_in();
    input.quote_token = String::new();
    assert!(matches!(
        run(p.reserve(&input, "res-key-1")),
        Err(BookingError::Invalid(_))
    ));
    let long_key = "k".repeat(201);
    for key in ["", "has space", long_key.as_str()] {
        assert!(matches!(
            run(p.reserve(&reserve_in(), key)),
            Err(BookingError::Invalid(_))
        ));
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_reserve_trims_notes_in_payload() {
    let rec = Rec::new(200, &data_body(receipt_json()));
    let mut input = reserve_in();
    input.notes = "  Late arrival  ".to_owned();
    run(port(rec.clone()).reserve(&input, KEY)).expect("reserve");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
    assert_eq!(sent["notes"], json!("Late arrival"));
}

#[test]
fn http_payment_non_stripe_checkout_is_unavailable() {
    for url in [
        "https://pay.example/checkout",
        "https://checkout.stripe.com.evil.example/x",
        "https://user@checkout.stripe.com/x",
        "https://checkout.stripe.com:8443/x",
        "http://checkout.stripe.com/x",
        "javascript:alert(1)",
    ] {
        assert!(!valid_checkout_url(url), "{url}");
        let rec = Rec::new(200, &data_body(payment_json(json!(url), Value::Null)));
        assert_eq!(
            run(port(rec).payment_status("pay-1.sig", None)),
            Err(BookingError::Unavailable(
                "invalid booking response".to_owned()
            )),
            "{url}"
        );
    }
    assert!(valid_checkout_url("https://checkout.stripe.com"));
    assert!(valid_checkout_url(
        "https://checkout.stripe.com/c/pay/cs_1?x=1"
    ));
}

#[test]
fn reserve_key_rules() {
    let key = reserve_key("0123456789abcdef0123456789abcdef").expect("key");
    assert_eq!(key, KEY);
    assert_eq!(key.len(), 36);
    assert_eq!(
        reserve_key("0123456789abcdef0123456789abcdef"),
        Some(key.clone())
    );
    assert_eq!(
        reserve_key("0123456789abcdef0123456789abcdeg"),
        None
    );
    assert_eq!(reserve_key("short"), None);
}

#[test]
fn search_form_helpers_validate_like_the_server() {
    let found = search_of("2026-11-01", "2026-11-03", "2", "4, 9", "1").expect("search");
    assert_eq!(found.adults, 2);
    assert_eq!(found.child_ages, vec![4, 9]);
    assert_eq!(found.quantity, 1);
    let adults_only = search_of("2026-11-01", "2026-11-03", "2", "", "1").expect("search");
    assert!(adults_only.child_ages.is_empty());
    assert_eq!(child_ages_of("4 9"), Some(vec![4, 9]));
    assert_eq!(child_ages_of("x"), None);
    for (arrival, departure, adults, children, quantity) in [
        ("2026-11-01", "2026-11-01", "2", "", "1"),
        ("2026-11-01", "2026-11-03", "x", "", "1"),
        ("2026-11-01", "2026-11-03", "0", "", "1"),
        ("2026-11-01", "2026-11-03", "2", "18", "1"),
        ("2026-11-01", "2026-11-03", "2", "", "21"),
        ("not-a-date", "2026-11-03", "2", "", "1"),
    ] {
        assert!(
            matches!(
                search_of(arrival, departure, adults, children, quantity),
                Err(BookingError::Invalid(_))
            ),
            "{arrival} {departure} {adults} {children} {quantity}"
        );
    }
}

#[test]
fn purchase_label_and_manage_href_follow_server_flags() {
    let flags = |new_work: bool, settle_existing: bool, history: bool| Purchases {
        new_work,
        settle_existing,
        history,
    };
    assert_eq!(purchase_label(&flags(true, false, true)), None);
    assert!(
        purchase_label(&flags(false, true, true))
            .expect("label")
            .contains("shorten or cancel")
    );
    assert!(
        purchase_label(&flags(false, false, true))
            .expect("label")
            .contains("history and documents")
    );
    let href = manage_href("acme", "tok.en+1");
    assert!(href.starts_with("/book/acme/manage#token="));
    assert!(!href.contains(' '));
    assert!(href.contains("tok.en"));
}

#[test]
fn mock_quote_and_reserve_records() {
    let mock = Mock::sample();
    let grant = run(mock.quote("hotel-1", &[room_choice()])).expect("quote");
    assert_eq!(grant.token, "quote-1.sig");
    assert_eq!(grant.quote.total, 300000);
    assert!(matches!(
        run(mock.quote("hotel-2", &[room_choice()])),
        Err(BookingError::NotFound)
    ));
    let receipt = run(mock.reserve(&reserve_in(), "res-key-1")).expect("reserve");
    assert_eq!(receipt.number, "BKG-1");
    assert_eq!(receipt.guest_name, " Ada ");
}

fn edit_room() -> EditRoom {
    EditRoom {
        stay_id: "room-1".to_owned(),
        room: Some(room_choice()),
    }
}

fn change_quote_json(kind: &str) -> Value {
    json!({
        "token": "prop-1.sig",
        "proposal": {
            "reservationId": "res-1",
            "version": 2,
            "kind": kind,
            "expiresAt": 1793500000,
            "dueNow": 300000,
            "refund": 0,
            "fee": 0,
            "items": [{
                "stayId": "room-1",
                "oldTotal": 300000,
                "newTotal": 300000,
                "fee": 0,
                "dueAtHotel": 0,
                "dueNow": 300000,
                "refund": 0,
                "quote": quote_json("hotel-1")
            }]
        }
    })
}

#[test]
fn http_change_quote_request_shape_and_parse() {
    let rec = Rec::new(200, &data_body(change_quote_json("change")));
    let grant = run(port(rec.clone()).change_quote("mgmt-1", ChangeKind::Change, &[edit_room()]))
        .expect("change quote");
    assert_eq!(grant.token, "prop-1.sig");
    assert_eq!(grant.kind, ChangeKind::Change);
    assert_eq!(grant.reservation_id, "res-1");
    assert_eq!(grant.version, 2);
    assert_eq!(grant.expires_at, 1793500000);
    assert_eq!(grant.due_now, 300000);
    assert_eq!(grant.items[0].stay_id, "room-1");
    assert_eq!(grant.items[0].quote.as_ref().expect("item quote").total, 300000);
    assert!(!format!("{grant:?}").contains("prop-1.sig"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/change-quote"
    );
    let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
    assert_eq!(
        sent,
        json!({
            "items": [{
                "stayId": "room-1",
                "room": {
                    "typeId": "deluxe", "rateId": "flex",
                    "arrival": "2026-11-01", "departure": "2026-11-03",
                    "adults": 2, "childAges": [7], "quantity": 1
                }
            }]
        })
    );
    assert_public_headers(&calls[0].2);
    assert_eq!(header(&calls[0].2, "authorization"), Some("Bearer mgmt-1"));
    assert_eq!(header(&calls[0].2, "origin"), Some("https://acme.example"));
}

#[test]
fn http_cancel_quote_and_confirm_shapes() {
    let cancel_body = data_body(json!({
        "token": "prop-2.sig",
        "proposal": {
            "reservationId": "res-1", "version": 2, "kind": "cancel",
            "expiresAt": 1793500000, "dueNow": 0, "refund": 295000, "fee": 5000,
            "items": [{
                "stayId": "room-1", "oldTotal": 300000, "newTotal": 5000,
                "fee": 5000, "dueAtHotel": 0, "dueNow": 0, "refund": 295000
            }]
        }
    }));
    let rec = Rec::new(200, &cancel_body);
    let items = [EditRoom {
        stay_id: "room-1".to_owned(),
        room: None,
    }];
    let grant = run(port(rec.clone()).change_quote("mgmt-1", ChangeKind::Cancel, &items))
        .expect("cancel quote");
    assert_eq!(grant.kind, ChangeKind::Cancel);
    assert_eq!(grant.fee, 5000);
    assert_eq!(grant.refund, 295000);
    assert_eq!(grant.items[0].quote, None);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/cancel-quote"
    );
    let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
    assert_eq!(sent, json!({"items": [{"stayId": "room-1"}]}));
    let confirm_body = data_body(json!({
        "id": "res-1", "number": "BKG-1", "state": "payment_pending",
        "checkoutUrl": "https://checkout.stripe.com/c/pay/cs_2",
        "attemptToken": "pay-9.sig", "expiresAt": 1793600000
    }));
    let rec = Rec::new(200, &confirm_body);
    let key = uuid_key("0123456789abcdef0123456789abcdef").expect("key");
    let receipt = run(port(rec.clone()).change_confirm(
        "mgmt-1",
        ChangeKind::Cancel,
        "prop-2.sig",
        2,
        &key,
        "res-1",
        "BKG-1",
    ))
    .expect("change confirm");
    assert_eq!(receipt.id, "res-1");
    assert_eq!(receipt.number, "BKG-1");
    assert_eq!(receipt.state, "payment_pending");
    assert_eq!(
        receipt.checkout_url.as_deref(),
        Some("https://checkout.stripe.com/c/pay/cs_2")
    );
    assert_eq!(receipt.expires_at, Some(1793600000));
    assert!(!format!("{receipt:?}").contains("pay-9.sig"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/cancel-confirm"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "authorization"), Some("Bearer mgmt-1"));
    let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
    assert_eq!(sent, json!({"proposalToken": "prop-2.sig", "version": 2}));
}

#[test]
fn http_change_validation_stays_local() {
    let rec = Rec::new(200, &data_body(change_quote_json("change")));
    let p = port(rec.clone());
    assert!(matches!(
        run(p.change_quote("has space", ChangeKind::Change, &[edit_room()])),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.change_quote("mgmt-1", ChangeKind::Change, &[])),
        Err(BookingError::Invalid(_))
    ));
    let many: Vec<EditRoom> = (0..21).map(|_| edit_room()).collect();
    assert!(matches!(
        run(p.change_quote("mgmt-1", ChangeKind::Change, &many)),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.change_quote(
            "mgmt-1",
            ChangeKind::Change,
            &[edit_room(), edit_room()]
        )),
        Err(BookingError::Invalid(_))
    ));
    let no_room = EditRoom {
        stay_id: "room-1".to_owned(),
        room: None,
    };
    assert!(matches!(
        run(p.change_quote("mgmt-1", ChangeKind::Change, &[no_room])),
        Err(BookingError::Invalid(_))
    ));
    let mut two = room_choice();
    two.quantity = 2;
    let bulk = EditRoom {
        stay_id: "room-1".to_owned(),
        room: Some(two),
    };
    assert!(matches!(
        run(p.change_quote("mgmt-1", ChangeKind::Change, &[bulk])),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.change_quote("mgmt-1", ChangeKind::Cancel, &[edit_room()])),
        Err(BookingError::Invalid(_))
    ));
    for (proposal, version, key, booking_id) in [
        ("", 2, "key-1", "res-1"),
        ("prop-1.sig", 0, "key-1", "res-1"),
        ("prop-1.sig", 2, "", "res-1"),
        ("prop-1.sig", 2, "key-1", ""),
    ] {
        assert!(matches!(
            run(p.change_confirm(
                "mgmt-1",
                ChangeKind::Change,
                proposal,
                version,
                key,
                booking_id,
                "BKG-1"
            )),
            Err(BookingError::Invalid(_))
        ));
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_change_response_rejections_are_unavailable() {
    let wrong_kind = Rec::new(200, &data_body(change_quote_json("cancel")));
    assert_eq!(
        run(port(wrong_kind).change_quote("mgmt-1", ChangeKind::Change, &[edit_room()])),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
    let mut empty_token = change_quote_json("change");
    empty_token["token"] = json!("");
    let rec = Rec::new(200, &data_body(empty_token));
    assert_eq!(
        run(port(rec).change_quote("mgmt-1", ChangeKind::Change, &[edit_room()])),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
    let mut mismatch = change_quote_json("change");
    mismatch["proposal"]["dueNow"] = json!(1);
    let rec = Rec::new(200, &data_body(mismatch));
    assert_eq!(
        run(port(rec).change_quote("mgmt-1", ChangeKind::Change, &[edit_room()])),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
    let wrong_id = Rec::new(
        200,
        &data_body(json!({"id": "res-2", "number": "BKG-1", "state": "confirmed"})),
    );
    assert_eq!(
        run(port(wrong_id).change_confirm(
            "mgmt-1",
            ChangeKind::Change,
            "prop-1.sig",
            2,
            KEY,
            "res-1",
            "BKG-1"
        )),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
    let evil = Rec::new(
        200,
        &data_body(json!({
            "id": "res-1", "number": "BKG-1", "state": "payment_pending",
            "checkoutUrl": "https://pay.example/x"
        })),
    );
    assert_eq!(
        run(port(evil).change_confirm(
            "mgmt-1",
            ChangeKind::Change,
            "prop-1.sig",
            2,
            KEY,
            "res-1",
            "BKG-1"
        )),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
}

#[test]
fn uuid_key_rules() {
    let key = uuid_key("0123456789abcdef0123456789abcdef").expect("key");
    assert_eq!(key, "01234567-89ab-4def-a123-456789abcdef");
    assert_eq!(key.len(), 36);
    assert_eq!(uuid_key("0123456789abcdef0123456789abcdef"), Some(key));
    assert_eq!(uuid_key("short"), None);
    assert_eq!(uuid_key("0123456789abcdef0123456789abcdeg"), None);
    assert!(uuid_key("0123456789ABCDEF0123456789ABCDEF").is_some());
}

#[test]
fn form_helpers_room_guest_edit() {
    let line = sample_quote().lines[0].clone();
    let room = room_of(&line, "2026-12-01", "2026-12-03", "3", "4, 9", "2").expect("room");
    assert_eq!(room.type_id, "deluxe");
    assert_eq!(room.rate_id, "flex");
    assert_eq!(room.adults, 3);
    assert_eq!(room.child_ages, vec![4, 9]);
    assert_eq!(room.quantity, 2);
    for (arrival, departure, adults, children, quantity) in [
        ("2026-12-01", "2026-12-03", "3", "4", "201"),
        ("2026-12-01", "2026-12-03", "x", "4", "1"),
        ("2026-12-01", "2026-12-01", "3", "4", "1"),
        ("2026-12-01", "2026-12-03", "3", "18", "1"),
    ] {
        assert!(
            matches!(
                room_of(&line, arrival, departure, adults, children, quantity),
                Err(BookingError::Invalid(_))
            ),
            "{arrival} {departure} {adults} {children} {quantity}"
        );
    }
    let (guest, guest_notes) =
        guest_of(" Ada ", "ada@example.com", " +66 1 000 ", " Late arrival ").expect("guest");
    assert_eq!(guest.name, "Ada");
    assert_eq!(guest.email, "ada@example.com");
    assert_eq!(guest_notes, "Late arrival");
    assert!(matches!(
        guest_of("Ada", "ada.example.com", "+66 1", ""),
        Err(BookingError::Invalid(_))
    ));
    let long_notes = "x".repeat(2001);
    assert!(matches!(
        guest_of("Ada", "ada@example.com", "+66 1", &long_notes),
        Err(BookingError::Invalid(_))
    ));
    let managed = Mock::sample().managed;
    let edit = edit_of(
        &managed.rooms[0],
        &managed.editable_rates[0],
        "2026-12-01",
        "2026-12-02",
    )
    .expect("edit");
    assert_eq!(edit.stay_id, "room-1");
    let choice = edit.room.expect("edit room");
    assert_eq!(choice.type_id, "deluxe");
    assert_eq!(choice.rate_id, "flex");
    assert_eq!(choice.quantity, 1);
    assert_eq!(choice.adults, 2);
    assert_eq!(choice.child_ages, vec![7]);
    assert!(matches!(
        edit_of(
            &managed.rooms[0],
            &managed.editable_rates[0],
            "2026-12-02",
            "2026-12-01"
        ),
        Err(BookingError::Invalid(_))
    ));
}

#[test]
fn mock_change_quote_and_confirm_records() {
    let mock = Mock::sample();
    let grant = run(mock.change_quote("mgmt-1", ChangeKind::Change, &[edit_room()]))
        .expect("change quote");
    assert_eq!(grant.token, "prop-1.sig");
    assert_eq!(grant.items[0].quote.as_ref().expect("quote").total, 300000);
    let cancel = run(mock.change_quote(
        "mgmt-1",
        ChangeKind::Cancel,
        &[EditRoom {
            stay_id: "room-1".to_owned(),
            room: None,
        }],
    ))
    .expect("cancel quote");
    assert_eq!(cancel.items[0].quote, None);
    assert_eq!(
        run(mock.change_quote("other", ChangeKind::Change, &[edit_room()])),
        Err(BookingError::Unauthorized)
    );
    let receipt = run(mock.change_confirm(
        "mgmt-1",
        ChangeKind::Change,
        "prop-1.sig",
        2,
        "key-1",
        "res-1",
        "BKG-1",
    ))
    .expect("change confirm");
    assert_eq!(receipt.id, "res-1");
    assert_eq!(receipt.number, "BKG-1");
    assert_eq!(receipt.state, "confirmed");
    assert_eq!(
        run(mock.change_confirm(
            "other",
            ChangeKind::Change,
            "prop-1.sig",
            2,
            "key-1",
            "res-1",
            "BKG-1"
        )),
        Err(BookingError::Unauthorized)
    );
}

#[test]
fn form_helpers_unicode_scalar_bounds() {
    let name200 = "🏨".repeat(200);
    let (guest, _) = guest_of(&name200, "ada@example.com", "+66 1", "").expect("guest");
    assert_eq!(guest.name.chars().count(), 200);
    assert!(matches!(
        guest_of(&"🏨".repeat(201), "ada@example.com", "+66 1", ""),
        Err(BookingError::Invalid(_))
    ));
    assert!(guest_of("Ada", "ada@example.com", "+66 1", &"🏨".repeat(2000)).is_ok());
    assert!(matches!(
        guest_of("Ada", "ada@example.com", "+66 1", &"🏨".repeat(2001)),
        Err(BookingError::Invalid(_))
    ));
    assert!(guest_of("Ada", "ada@example.com", &"🏨".repeat(80), "").is_ok());
    assert!(matches!(
        guest_of("Ada", "ada@example.com", &"🏨".repeat(81), ""),
        Err(BookingError::Invalid(_))
    ));
    let local64 = format!("{}@example.com", "🏨".repeat(64));
    assert!(guest_of("Ada", &local64, "+66 1", "").is_ok());
    let local65 = format!("{}@example.com", "🏨".repeat(65));
    assert!(matches!(
        guest_of("Ada", &local65, "+66 1", ""),
        Err(BookingError::Invalid(_))
    ));
    let mut line = sample_quote().lines[0].clone();
    line.type_id = "🏨".repeat(128);
    assert!(room_of(&line, "2026-12-01", "2026-12-03", "2", "", "1").is_ok());
    line.type_id = "🏨".repeat(129);
    assert!(matches!(
        room_of(&line, "2026-12-01", "2026-12-03", "2", "", "1"),
        Err(BookingError::Invalid(_))
    ));
}

#[derive(Clone)]
struct Seq {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    queue: Arc<Mutex<Vec<(u16, String)>>>,
}

impl Seq {
    fn new(replies: Vec<(u16, String)>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            queue: Arc::new(Mutex::new(replies)),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
        self.log.lock().expect("log lock").clone()
    }

    fn next(&self) -> TransportResponse {
        let mut queue = self.queue.lock().expect("queue lock");
        let (status, body) = if queue.is_empty() {
            (500, String::new())
        } else {
            queue.remove(0)
        };
        TransportResponse { status, body }
    }
}

impl Transport for Seq {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            String::new(),
        ));
        Ok(self.next())
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "POST".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        Ok(self.next())
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "PATCH".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        Ok(self.next())
    }
}

#[test]
fn http_quote_then_reserve_sequence_uses_grant_and_key() {
    let quote_body = data_body(json!({"token": "quote-9.sig", "quote": quote_json("hotel-1")}));
    let seq = Seq::new(vec![(200, quote_body), (200, data_body(receipt_json()))]);
    let p = HttpBookingPort::new(
        "https://acme.example",
        "acme",
        "https://acme.example",
        stale_headers(),
        seq.clone(),
    )
    .expect("port");
    let grant = run(p.quote("hotel-1", &[room_choice()])).expect("quote");
    let key = uuid_key("0123456789abcdef0123456789abcdef").expect("key");
    let mut input = reserve_in();
    input.quote_token = grant.token.clone();
    let receipt = run(p.reserve(&input, &key)).expect("reserve");
    assert_eq!(receipt.number, "BKG-1");
    assert_eq!(receipt.state, "payment_pending");
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "POST");
    assert!(calls[0].1.ends_with("/quote"));
    assert_eq!(calls[1].0, "POST");
    assert!(calls[1].1.ends_with("/reservations"));
    let sent: Value = serde_json::from_str(&calls[1].3).expect("sent json");
    assert_eq!(sent["quoteToken"], json!("quote-9.sig"));
    assert_public_headers(&calls[0].2);
    assert_eq!(header(&calls[0].2, "authorization"), None);
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    assert_public_headers(&calls[1].2);
    assert_eq!(header(&calls[1].2, "authorization"), None);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some(key.as_str()));
}

#[test]
fn http_reserve_retry_after_unavailable_replays_same_key_and_keeps_selection() {
    let cart = add_sel(&Vec::new(), sel_item("flex", 1)).expect("add flex");
    let cart = add_sel(&cart, sel_item("saver", 2)).expect("add saver");
    let kept = cart.clone();
    let intent = sel_rooms(&cart);
    let seq = Seq::new(vec![
        (503, err_body("UNAVAILABLE", "Status unavailable")),
        (200, data_body(receipt_json())),
    ]);
    let p = HttpBookingPort::new(
        "https://acme.example",
        "acme",
        "https://acme.example",
        stale_headers(),
        seq.clone(),
    )
    .expect("port");
    let key = uuid_key("0123456789abcdef0123456789abcdef").expect("key");
    let input = reserve_in();
    let failed = run(p.reserve(&input, &key)).expect_err("first reserve uncertain");
    assert!(matches!(failed, BookingError::Unavailable(_)), "{failed:?}");
    assert!(retryable(&failed));
    assert!(!definitive(&failed));
    assert!(definitive(&BookingError::Unauthorized));
    assert!(!submit_ok(true));
    assert_eq!(cart, kept);
    assert_eq!(sel_rooms(&cart), intent);
    assert!(quote_fits(&intent, &cart));
    let receipt = run(p.reserve(&input, &key)).expect("reserve retry");
    assert_eq!(receipt.number, "BKG-1");
    assert_eq!(receipt.state, "payment_pending");
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        assert_eq!(call.0, "POST");
        assert_eq!(
            call.1,
            "https://acme.example/api/public/booking/acme/reservations"
        );
        assert_eq!(header(&call.2, "idempotency-key"), Some(key.as_str()));
        assert_eq!(header(&call.2, "authorization"), None);
        assert_public_headers(&call.2);
    }
    assert_eq!(calls[0].3, calls[1].3);
}

#[test]
fn http_recover_request_shape_and_message_parse() {
    let rec = Rec::new(200, &data_body(json!({"message": RECOVERY_MESSAGE})));
    let found = run(port(rec.clone()).recover(" BKG-1 ", " ADA@Example.COM "))
        .expect("recover read");
    assert_eq!(found, RECOVERY_MESSAGE);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/recover"
    );
    let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
    assert_eq!(sent, json!({"number": "BKG-1", "email": "ada@example.com"}));
    assert_public_headers(&calls[0].2);
    assert_eq!(header(&calls[0].2, "authorization"), None);
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    assert_eq!(header(&calls[0].2, "origin"), Some("https://acme.example"));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
}

#[test]
fn http_recover_wrong_or_missing_message_is_unavailable() {
    for body in [
        data_body(json!({"message": "other"})),
        data_body(json!({})),
        data_body(json!({"message": 42})),
    ] {
        let rec = Rec::new(200, &body);
        assert_eq!(
            run(port(rec).recover("BKG-1", "ada@example.com")),
            Err(BookingError::Unavailable(
                "invalid booking response".to_owned()
            ))
        );
    }
}

#[test]
fn http_recover_denied_generic404_and_transport_are_errors() {
    let denied = Rec::new(
        403,
        &err_body("ORIGIN_FORBIDDEN", "Use the booking website"),
    );
    assert_eq!(
        run(port(denied).recover("BKG-1", "ada@example.com")),
        Err(BookingError::Unauthorized)
    );
    let generic = Rec::new(404, &err_body("NOT_FOUND", "Not found."));
    assert_eq!(
        run(port(generic).recover("BKG-1", "ada@example.com")),
        Err(BookingError::NotFound)
    );
    let down = Rec::down("timeout");
    assert_eq!(
        run(port(down).recover("BKG-1", "ada@example.com")),
        Err(BookingError::Unavailable("timeout".to_owned()))
    );
}

#[test]
fn http_recover_validation_stays_local() {
    let rec = Rec::new(200, &data_body(json!({"message": RECOVERY_MESSAGE})));
    let p = port(rec.clone());
    let long_number = "N".repeat(101);
    let long_email = format!("{}@b.c", "a".repeat(251));
    for (number, email) in [
        ("", "ada@example.com"),
        ("   ", "ada@example.com"),
        (long_number.as_str(), "ada@example.com"),
        ("BKG-1", ""),
        ("BKG-1", "   "),
        ("BKG-1", long_email.as_str()),
        ("BKG-1", "ada.example.com"),
    ] {
        assert!(matches!(
            run(p.recover(number, email)),
            Err(BookingError::Invalid(_))
        ));
    }
    assert!(rec.calls().is_empty());
    let max_number = "N".repeat(100);
    let max_email = format!("{}@b.c", "a".repeat(250));
    assert_eq!(max_email.chars().count(), 254);
    assert_eq!(
        run(p.recover(&max_number, &max_email)).expect("recover read"),
        RECOVERY_MESSAGE
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn mock_recover_never_reveals_match_and_failure_surfaces() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.recover("BKG-1", "ada@example.com")).expect("recover"),
        RECOVERY_MESSAGE
    );
    assert_eq!(
        run(mock.recover("BKG-9", "nobody@example.com")).expect("recover"),
        RECOVERY_MESSAGE
    );
    let mut failing = Mock::sample();
    failing.fail = Some(BookingError::Unavailable("down".to_owned()));
    assert_eq!(
        run(failing.recover("BKG-1", "ada@example.com")),
        Err(BookingError::Unavailable("down".to_owned()))
    );
}

#[test]
fn form_helpers_recover_trims_and_lowercases() {
    assert_eq!(
        recover_of(" BK-1 ", " ADA@Example.COM ").expect("recover input"),
        ("BK-1".to_owned(), "ada@example.com".to_owned())
    );
    assert!(matches!(
        recover_of("", "ada@example.com"),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        recover_of("BK-1", "ada.example.com"),
        Err(BookingError::Invalid(_))
    ));
}

fn sel_item(rate_id: &str, quantity: i64) -> Sel {
    let mut room = room_choice();
    room.rate_id = rate_id.to_owned();
    room.quantity = quantity;
    Sel {
        room,
        label: format!("Deluxe · {rate_id}"),
    }
}

#[test]
fn selection_add_drop_and_rooms_follow_order() {
    let empty: Vec<Sel> = Vec::new();
    let one = add_sel(&empty, sel_item("flex", 2)).expect("add");
    let two = add_sel(&one, sel_item("flex", 2)).expect("duplicate rate allowed");
    let three = add_sel(&two, sel_item("saver", 1)).expect("add");
    assert_eq!(sel_qty(&three), 5);
    assert_eq!(
        sel_rooms(&three)
            .iter()
            .map(|room| room.rate_id.as_str())
            .collect::<Vec<_>>(),
        vec!["flex", "flex", "saver"]
    );
    assert_eq!(drop_sel(&three, 1), add_sel(&one, sel_item("saver", 1)).expect("rebuild"));
    assert_eq!(drop_sel(&three, 9), three);
    assert_eq!(sel_qty(&drop_sel(&three, 0)), 3);
}

#[test]
fn selection_caps_match_quote_limits() {
    let mut cart: Vec<Sel> = Vec::new();
    for _ in 0..10 {
        cart = add_sel(&cart, sel_item("flex", 2)).expect("add");
    }
    assert_eq!(cart.len(), 10);
    assert_eq!(sel_qty(&cart), 20);
    assert!(matches!(
        add_sel(&cart, sel_item("flex", 1)),
        Err(BookingError::Invalid(_))
    ));
    let nineteen = add_sel(&drop_sel(&cart, 0), sel_item("saver", 1)).expect("add");
    assert!(matches!(
        add_sel(&nineteen, sel_item("saver", 2)),
        Err(BookingError::Invalid(_))
    ));
}

#[test]
fn selection_rejects_invalid_room_and_labels() {
    let mut bad = sel_item("flex", 1);
    bad.room.departure = bad.room.arrival.clone();
    assert!(matches!(
        add_sel(&[], bad),
        Err(BookingError::Invalid(_))
    ));
    let line = &sample_quote().lines[0];
    assert_eq!(sel_label(line), "Deluxe Sea View · Flexible");
}

#[test]
fn http_quote_multi_room_payload_then_reserve() {
    let mut quote = quote_json("hotel-1");
    let mut second_line = quote["lines"][0].clone();
    second_line["typeId"] = json!("suite");
    second_line["rateId"] = json!("saver");
    second_line["quantity"] = json!(2);
    quote["lines"]
        .as_array_mut()
        .expect("lines")
        .push(second_line);
    let quote_body = data_body(json!({"token": "quote-7.sig", "quote": quote}));
    let seq = Seq::new(vec![(200, quote_body), (200, data_body(receipt_json()))]);
    let p = HttpBookingPort::new(
        "https://acme.example",
        "acme",
        "https://acme.example",
        stale_headers(),
        seq.clone(),
    )
    .expect("port");
    let mut second = room_choice();
    second.type_id = "suite".to_owned();
    second.rate_id = "saver".to_owned();
    second.quantity = 2;
    let rooms = sel_rooms(&[
        Sel {
            room: room_choice(),
            label: "a".to_owned(),
        },
        Sel {
            room: second,
            label: "b".to_owned(),
        },
    ]);
    let grant = run(p.quote("hotel-1", &rooms)).expect("quote");
    assert_eq!(grant.quote.lines.len(), 2);
    assert_eq!(grant.quote.lines[1].type_id, "suite");
    assert_eq!(grant.quote.lines[1].rate_id, "saver");
    assert_eq!(grant.quote.lines[1].quantity, 2);
    let key = uuid_key("0123456789abcdef0123456789abcdef").expect("key");
    let mut input = reserve_in();
    input.quote_token = grant.token.clone();
    run(p.reserve(&input, &key)).expect("reserve");
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
    assert_eq!(sent["propertyId"], json!("hotel-1"));
    let sent_rooms = sent["rooms"].as_array().expect("rooms");
    assert_eq!(sent_rooms.len(), 2);
    assert_eq!(sent_rooms[0]["rateId"], json!("flex"));
    assert_eq!(sent_rooms[0]["quantity"], json!(1));
    assert_eq!(sent_rooms[1]["typeId"], json!("suite"));
    assert_eq!(sent_rooms[1]["rateId"], json!("saver"));
    assert_eq!(sent_rooms[1]["quantity"], json!(2));
    let reserved: Value = serde_json::from_str(&calls[1].3).expect("sent json");
    assert_eq!(reserved["quoteToken"], json!("quote-7.sig"));
}

#[test]
fn view_none_is_wait_and_ready_exposes_the_same_value() {
    let none: Option<Result<Vec<Hotel>, BookingError>> = None;
    assert!(matches!(view(none.as_ref()), View::Wait));
    let hotels = Mock::sample().hotels;
    let ready = Some(Ok(hotels.clone()));
    match view(ready.as_ref()) {
        View::Ready(found) => {
            assert_eq!(found, &hotels);
            assert_eq!(found.len(), 2);
            assert_eq!(found[0].id, "hotel-1");
            let Some(Ok(inner)) = ready.as_ref() else {
                panic!("expected ready hotels");
            };
            assert!(std::ptr::eq(found, inner));
        }
        View::Wait | View::Fail(_) => panic!("expected ready hotels"),
    }
    let missing: Option<Result<Option<PaymentStatus>, BookingError>> = Some(Ok(None));
    match view(missing.as_ref()) {
        View::Ready(None) => {}
        View::Wait | View::Fail(_) | View::Ready(Some(_)) => {
            panic!("expected ready none");
        }
    }
    let payment = Mock::sample().payment;
    let ready_payment = Some(Ok(Some(payment.clone())));
    match view(ready_payment.as_ref()) {
        View::Ready(Some(found)) => {
            assert_eq!(found, &payment);
            assert_eq!(found.number, "BKG-1");
            assert_eq!(found.attempt_token, "pay-1.sig");
        }
        View::Wait | View::Fail(_) | View::Ready(None) => {
            panic!("expected ready payment");
        }
    }
}

#[test]
fn view_fail_exposes_the_same_error() {
    for error in [
        BookingError::Unauthorized,
        BookingError::NotFound,
        BookingError::Unavailable("down".to_owned()),
        BookingError::Invalid("bad".to_owned()),
        BookingError::Conflict("changed".to_owned()),
    ] {
        let failed: Option<Result<Vec<Hotel>, BookingError>> = Some(Err(error.clone()));
        match view(failed.as_ref()) {
            View::Fail(found) => {
                assert_eq!(found, &error);
                let Some(Err(inner)) = failed.as_ref() else {
                    panic!("expected failed hotels");
                };
                assert!(std::ptr::eq(found, inner));
            }
            View::Wait | View::Ready(_) => panic!("expected fail for {error:?}"),
        }
    }
}

#[test]
fn valid_origin_accepts_exact_https_origins() {
    for origin in [
        "https://acme.example",
        "https://acme.example.test",
        "https://booking.acme.example:443",
        "https://acme.example:8443",
        "https://acme.example:1",
        "https://acme.example:65535",
        "https://127.0.0.1",
        "https://127.0.0.1:3100",
        "https://ACME.EXAMPLE",
    ] {
        assert!(valid_origin(origin), "{origin}");
    }
}

#[test]
fn valid_origin_rejects_non_exact_or_bad_port_origins() {
    for origin in [
        "",
        "https://",
        "http://acme.example",
        "HTTPS://acme.example",
        "acme.example",
        "https://acme.example/",
        "https://acme.example/path",
        "https://acme.example?x=1",
        "https://acme.example#top",
        "https://user@acme.example",
        "https://user:pass@acme.example",
        "https://acme.example:0",
        "https://acme.example:00",
        "https://acme.example:65536",
        "https://acme.example:99999",
        "https://acme.example:123456",
        "https://acme.example:",
        "https://acme.example:abc",
        "https://acme.example:-1",
        "https://acme.example:443 ",
        "https://acme.example:443:8443",
        "https://:443",
        "https://acme example",
        "https://acme.example\t",
    ] {
        assert!(!valid_origin(origin), "{origin:?}");
    }
}

#[test]
fn payment_status_debug_redacts_management_and_attempt_tokens() {
    let mut payment = Mock::sample().payment;
    payment.management_token = Some("mgmt-secret-1".to_owned());
    payment.attempt_token = "pay-secret-1.sig".to_owned();
    let shown = format!("{payment:?}");
    assert!(!shown.contains("mgmt-secret-1"), "{shown}");
    assert!(!shown.contains("pay-secret-1.sig"), "{shown}");
    assert!(shown.contains("management_token: Some(\"***\")"), "{shown}");
    assert!(shown.contains("attempt_token: \"***\""), "{shown}");
    assert!(shown.contains("number: \"BKG-1\""), "{shown}");
    assert_eq!(payment.management_token.as_deref(), Some("mgmt-secret-1"));
    assert_eq!(payment.attempt_token, "pay-secret-1.sig");
    let pretty = format!("{payment:#?}");
    assert!(!pretty.contains("mgmt-secret-1"), "{pretty}");
    assert!(!pretty.contains("pay-secret-1.sig"), "{pretty}");
    let mut bare = payment.clone();
    bare.management_token = None;
    bare.attempt_token = String::new();
    let bare_shown = format!("{bare:?}");
    assert!(bare_shown.contains("management_token: None"), "{bare_shown}");
    assert!(bare_shown.contains("attempt_token: \"***\""), "{bare_shown}");
}

#[test]
fn pending_change_debug_redacts_attempt_token() {
    let pending = PendingChange {
        attempt_token: "change-secret.sig".to_owned(),
        expires_at: 1793500000,
    };
    let shown = format!("{pending:?}");
    assert!(!shown.contains("change-secret"), "{shown}");
    assert!(shown.contains("attempt_token: \"***\""), "{shown}");
    assert!(shown.contains("expires_at: 1793500000"), "{shown}");
    assert_eq!(pending.attempt_token, "change-secret.sig");
    let pretty = format!("{pending:#?}");
    assert!(!pretty.contains("change-secret"), "{pretty}");
    let mut booking = Mock::sample().managed;
    booking.pending_change = Some(pending.clone());
    let shown_booking = format!("{booking:?}");
    assert!(!shown_booking.contains("change-secret"), "{shown_booking}");
    assert!(shown_booking.contains("attempt_token: \"***\""), "{shown_booking}");
    assert_eq!(pending_attempt(&booking), Some("change-secret.sig"));
}

fn cancel_body() -> String {
    data_body(json!({
        "id": "res-1", "number": "BKG-1", "state": "cancelled"
    }))
}

#[test]
fn http_cancel_booking_request_shape_and_receipt_parse() {
    let rec = Rec::new(200, &cancel_body());
    let receipt = run(port(rec.clone()).cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1"))
        .expect("cancel booking");
    assert_eq!(receipt.id, "res-1");
    assert_eq!(receipt.number, "BKG-1");
    assert_eq!(receipt.state, "cancelled");
    assert_eq!(receipt.checkout_url, None);
    assert_eq!(receipt.attempt_token, None);
    assert_eq!(receipt.expires_at, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://acme.example/api/public/booking/acme/cancel"
    );
    assert_public_headers(&calls[0].2);
    assert_eq!(
        header(&calls[0].2, "authorization"),
        Some(format!("Bearer {}", "mgmt-1").as_str())
    );
    assert_eq!(header(&calls[0].2, "origin"), Some("https://acme.example"));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("cancel-key-1")
    );
    let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
    assert_eq!(sent, json!({"version": 2}));
}

#[test]
fn http_cancel_booking_validation_stays_local() {
    let rec = Rec::new(200, &cancel_body());
    let p = port(rec.clone());
    assert!(matches!(
        run(p.cancel_booking("has space", "cancel-key-1", 2, "res-1", "BKG-1")),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.cancel_booking("", "cancel-key-1", 2, "res-1", "BKG-1")),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.cancel_booking("mgmt-1", "cancel-key-1", 2, "", "BKG-1")),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "")),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.cancel_booking("mgmt-1", "", 2, "res-1", "BKG-1")),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.cancel_booking("mgmt-1", "has space", 2, "res-1", "BKG-1")),
        Err(BookingError::Invalid(_))
    ));
    assert!(matches!(
        run(p.cancel_booking("mgmt-1", "cancel-key-1", 0, "res-1", "BKG-1")),
        Err(BookingError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_cancel_booking_denied_and_transport_are_errors() {
    let denied = Rec::new(
        401,
        &err_body("PMS_LINK_EXPIRED", "This booking link is no longer valid"),
    );
    assert_eq!(
        run(port(denied).cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")),
        Err(BookingError::Unauthorized)
    );
    let forbidden = Rec::new(403, &err_body("ORIGIN_FORBIDDEN", "Use the booking website"));
    assert_eq!(
        run(port(forbidden).cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")),
        Err(BookingError::Unauthorized)
    );
    let missing = Rec::new(404, &err_body("NOT_FOUND", "Not found."));
    assert_eq!(
        run(port(missing).cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")),
        Err(BookingError::NotFound)
    );
    let down = Rec::down("connection refused");
    assert_eq!(
        run(port(down).cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")),
        Err(BookingError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn http_cancel_booking_receipt_mismatch_is_unavailable() {
    for body in [
        json!({"id": "res-2", "number": "BKG-1", "state": "cancelled"}),
        json!({"id": "res-1", "number": "BKG-2", "state": "cancelled"}),
        json!({"id": "res-1", "number": "BKG-1", "state": ""}),
        json!({"id": "res-1", "number": "BKG-1"}),
    ] {
        let rec = Rec::new(200, &data_body(body));
        assert_eq!(
            run(port(rec).cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")),
            Err(BookingError::Unavailable(
                "invalid booking response".to_owned()
            ))
        );
    }
}

#[test]
fn http_cancel_booking_replay_same_token_same_receipt() {
    let rec = Rec::new(200, &cancel_body());
    let p = port(rec.clone());
    let first = run(p.cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")).expect("first cancel");
    let second = run(p.cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")).expect("replay cancel");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        assert_eq!(
            call.1,
            "https://acme.example/api/public/booking/acme/cancel"
        );
        assert_eq!(
            header(&call.2, "authorization"),
            Some(format!("Bearer {}", "mgmt-1").as_str())
        );
        assert_eq!(header(&call.2, "idempotency-key"), Some("cancel-key-1"));
    }
}

#[test]
fn cancel_all_gate_follows_flags_and_reserved_rooms() {
    let mut booking = Mock::sample().managed;
    assert!(!can_cancel_all(&booking));
    booking.purchases.settle_existing = true;
    assert!(can_cancel_all(&booking));
    booking.rooms[0].state = "cancelled".to_owned();
    assert!(!can_cancel_all(&booking));
    booking.rooms.clear();
    booking.purchases.settle_existing = true;
    assert!(!can_cancel_all(&booking));
}

#[test]
fn mock_cancel_booking_records_and_denies() {
    let mock = Mock::sample();
    let receipt = run(mock.cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")).expect("mock cancel");
    assert_eq!(receipt.id, "res-1");
    assert_eq!(receipt.number, "BKG-1");
    assert_eq!(receipt.state, "cancelled");
    assert_eq!(
        run(mock.cancel_booking("other", "cancel-key-1", 2, "res-1", "BKG-1")),
        Err(BookingError::Unauthorized)
    );
    assert_eq!(
        run(mock.cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-9")),
        Err(BookingError::Unauthorized)
    );
}

fn pay_status(state: &str, refund: Option<&str>) -> PaymentStatus {
    PaymentStatus {
        number: "BKG-1".to_owned(),
        state: state.to_owned(),
        payment_state: "received".to_owned(),
        hotel_id: "hotel-1".to_owned(),
        hotel_name: "Hotel One".to_owned(),
        checkout_url: None,
        management_token: None,
        refund_state: refund.map(|seen| seen.to_owned()),
        attempt_token: "pay-1.sig".to_owned(),
        expires_at: 1793400000,
    }
}

fn pay_body(state: &str, refund: Value, number: &str, hotel_id: &str) -> String {
    let mut data = payment_json(Value::Null, json!("mgmt-1"));
    let object = data.as_object_mut().expect("object");
    object.insert("state".to_owned(), json!(state));
    object.insert("refundState".to_owned(), refund);
    object.insert("number".to_owned(), json!(number));
    object.insert("hotel".to_owned(), json!({"id": hotel_id, "name": "Hotel One", "address": "1 Beach Road", "contactEmail": "stay@hotel.example", "contactPhone": "+66 2 000 0000"}));
    data_body(data)
}

#[test]
fn poll_gates_match_payment_return_states() {
    assert!(polls(&pay_status("payment_pending", None)));
    assert!(polls(&pay_status("expired", None)));
    assert!(polls(&pay_status("refund_review", None)));
    assert!(polls(&pay_status("refund_review", Some("requested"))));
    assert!(!polls(&pay_status("refund_review", Some("succeeded"))));
    assert!(polls(&pay_status("confirmed", Some("requested"))));
    assert!(polls(&pay_status("confirmed", Some("failed"))));
    assert!(!polls(&pay_status("confirmed", Some("succeeded"))));
    assert!(!polls(&pay_status("confirmed", None)));
    assert!(!polls(&pay_status("cancelled", None)));
    assert!(!polls(&pay_status("paid", None)));
    assert_eq!(pay_title(&pay_status("payment_pending", None)), "Waiting for payment");
    assert_eq!(pay_title(&pay_status("expired", None)), "Payment period expired");
    assert_eq!(pay_title(&pay_status("refund_review", None)), "Payment needs review");
    assert_eq!(pay_title(&pay_status("confirmed", None)), "Booking confirmed");
    assert_eq!(pay_title(&pay_status("cancelled", None)), "Booking cancelled");
    assert_eq!(pay_title(&pay_status("paid", None)), "Checking booking status");
    assert_eq!(
        pay_note(&pay_status("payment_pending", None)),
        "Your room is held for 30 minutes. Complete payment in Stripe Checkout."
    );
    assert_eq!(
        pay_note(&pay_status("confirmed", None)),
        "Payment confirmed. A confirmation email and private management link are on the way."
    );
    let mut pay_at_hotel = pay_status("confirmed", None);
    pay_at_hotel.payment_state = "pay_at_hotel".to_owned();
    assert_eq!(
        pay_note(&pay_at_hotel),
        "Your room is reserved. Pay the balance at the hotel."
    );
    assert_eq!(
        pay_note(&pay_status("refund_review", None)),
        "The hold expired before payment confirmation. Finance will review a refund."
    );
    assert_eq!(
        pay_note(&pay_status("expired", None)),
        "The reservation is no longer held."
    );
}

#[test]
fn pin_rules_hold_for_payment_return() {
    let first = pay_status("payment_pending", None);
    assert!(pin_ok(&first, &pay_status("confirmed", None)));
    let mut other_number = pay_status("confirmed", None);
    other_number.number = "BKG-2".to_owned();
    assert!(!pin_ok(&first, &other_number));
    let mut other_hotel = pay_status("confirmed", None);
    other_hotel.hotel_id = "hotel-2".to_owned();
    assert!(!pin_ok(&first, &other_hotel));
    let mut other_attempt = pay_status("confirmed", None);
    other_attempt.attempt_token = "pay-2.sig".to_owned();
    assert!(!pin_ok(&first, &other_attempt));
    assert!(auto_poll(&BookingError::Unavailable("down".to_owned())));
    assert!(auto_poll(&BookingError::NotFound));
    assert!(!auto_poll(&BookingError::Unauthorized));
}

#[test]
fn http_payment_poll_sequence_pending_expired_confirmed_stops() {
    let seq = Seq::new(vec![
        (200, pay_body("payment_pending", Value::Null, "BKG-1", "hotel-1")),
        (200, pay_body("expired", Value::Null, "BKG-1", "hotel-1")),
        (
            200,
            pay_body("confirmed", json!("succeeded"), "BKG-1", "hotel-1"),
        ),
    ]);
    let p = HttpBookingPort::new(
        "https://acme.example",
        "acme",
        "https://acme.example",
        stale_headers(),
        seq.clone(),
    )
    .expect("port");
    let mut shown = run(p.payment_status("pay-1.sig", Some("hotel-1")))
        .expect("initial read")
        .expect("payment record");
    assert_eq!(shown.state, "payment_pending");
    assert!(polls(&shown));
    for want in ["expired", "confirmed"] {
        let next = run(p.payment_status("pay-1.sig", Some("hotel-1")))
            .expect("poll read")
            .expect("payment record");
        assert!(pin_ok(&shown, &next));
        shown = next;
        assert_eq!(shown.state, want);
    }
    assert!(!polls(&shown));
    let calls = seq.calls();
    assert_eq!(calls.len(), 3);
    for call in &calls {
        assert_eq!(call.0, "GET");
        assert_eq!(
            call.1,
            "https://acme.example/api/public/booking/acme/reservations?attempt=pay-1.sig"
        );
        assert_public_headers(&call.2);
        assert_eq!(header(&call.2, "authorization"), None);
        assert_eq!(header(&call.2, "origin"), None);
        assert_eq!(header(&call.2, "idempotency-key"), None);
    }
}

#[test]
fn http_payment_poll_replay_reads_identically() {
    let rec = Rec::new(
        200,
        &pay_body("payment_pending", Value::Null, "BKG-1", "hotel-1"),
    );
    let p = port(rec.clone());
    let first = run(p.payment_status("pay-1.sig", Some("hotel-1"))).expect("first read");
    let second = run(p.payment_status("pay-1.sig", Some("hotel-1"))).expect("replay read");
    assert_eq!(first, second);
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_payment_poll_identity_mismatch_fails_closed() {
    let seq = Seq::new(vec![
        (200, pay_body("payment_pending", Value::Null, "BKG-1", "hotel-1")),
        (200, pay_body("confirmed", Value::Null, "BKG-2", "hotel-1")),
    ]);
    let p = HttpBookingPort::new(
        "https://acme.example",
        "acme",
        "https://acme.example",
        stale_headers(),
        seq.clone(),
    )
    .expect("port");
    let shown = run(p.payment_status("pay-1.sig", Some("hotel-1")))
        .expect("initial read")
        .expect("payment record");
    let next = run(p.payment_status("pay-1.sig", Some("hotel-1")))
        .expect("poll read")
        .expect("payment record");
    assert!(!pin_ok(&shown, &next));
    let foreign = Seq::new(vec![
        (200, pay_body("payment_pending", Value::Null, "BKG-1", "hotel-1")),
        (200, pay_body("confirmed", Value::Null, "BKG-1", "hotel-2")),
    ]);
    let p2 = HttpBookingPort::new(
        "https://acme.example",
        "acme",
        "https://acme.example",
        stale_headers(),
        foreign.clone(),
    )
    .expect("port");
    let shown2 = run(p2.payment_status("pay-1.sig", Some("hotel-1")))
        .expect("initial read")
        .expect("payment record");
    assert!(polls(&shown2));
    assert_eq!(
        run(p2.payment_status("pay-1.sig", Some("hotel-1"))).expect("poll read"),
        None
    );
    assert_eq!(foreign.calls().len(), 2);
}

#[test]
fn http_payment_poll_forbidden_stops_and_unavailable_retains() {
    let denied = Seq::new(vec![
        (200, pay_body("payment_pending", Value::Null, "BKG-1", "hotel-1")),
        (403, err_body("ORIGIN_FORBIDDEN", "Use the booking website")),
    ]);
    let p = HttpBookingPort::new(
        "https://acme.example",
        "acme",
        "https://acme.example",
        stale_headers(),
        denied.clone(),
    )
    .expect("port");
    let shown = run(p.payment_status("pay-1.sig", Some("hotel-1")))
        .expect("initial read")
        .expect("payment record");
    assert!(polls(&shown));
    let error = run(p.payment_status("pay-1.sig", Some("hotel-1"))).expect_err("poll denied");
    assert_eq!(error, BookingError::Unauthorized);
    assert!(!auto_poll(&error));
    assert_eq!(shown.state, "payment_pending");
    let flaky = Seq::new(vec![
        (200, pay_body("payment_pending", Value::Null, "BKG-1", "hotel-1")),
        (503, err_body("UNAVAILABLE", "Status unavailable")),
        (200, pay_body("confirmed", Value::Null, "BKG-1", "hotel-1")),
    ]);
    let p2 = HttpBookingPort::new(
        "https://acme.example",
        "acme",
        "https://acme.example",
        stale_headers(),
        flaky.clone(),
    )
    .expect("port");
    let shown2 = run(p2.payment_status("pay-1.sig", Some("hotel-1")))
        .expect("initial read")
        .expect("payment record");
    let error2 = run(p2.payment_status("pay-1.sig", Some("hotel-1"))).expect_err("poll down");
    assert!(matches!(error2, BookingError::Unavailable(_)));
    assert!(auto_poll(&error2));
    assert_eq!(shown2.state, "payment_pending");
    let next = run(p2.payment_status("pay-1.sig", Some("hotel-1")))
        .expect("poll read")
        .expect("payment record");
    assert!(pin_ok(&shown2, &next));
    assert!(!polls(&next));
    assert_eq!(flaky.calls().len(), 3);
    assert_eq!(denied.calls().len(), 2);
}

#[test]
fn http_catalog_room_content_details_parse() {
    let mut hotel = hotel_json("hotel-1");
    let room = &mut hotel["roomContent"][0];
    room["beds"] = json!("King bed");
    room["sizeSqm"] = json!(32);
    room["amenities"] = json!("Sea-view balcony");
    room["images"] = json!([{"publicationId": "room-1", "alt": "Deluxe room"}]);
    let rec = Rec::new(200, &data_body(json!([hotel])));
    let found = run(port(rec).catalog()).expect("catalog read");
    assert_eq!(found[0].rooms[0].beds, "King bed");
    assert_eq!(found[0].rooms[0].size_sqm, Some(32));
    assert_eq!(found[0].rooms[0].amenities, "Sea-view balcony");
    assert_eq!(found[0].rooms[0].images.len(), 1);
    assert_eq!(found[0].rooms[0].images[0].publication_id, "room-1");
    assert_eq!(found[0].rooms[0].images[0].alt, "Deluxe room");
    let bare = Rec::new(200, &data_body(json!([hotel_json("hotel-1")])));
    let found = run(port(bare).catalog()).expect("catalog read");
    assert_eq!(found[0].rooms[0].beds, "");
    assert_eq!(found[0].rooms[0].size_sqm, None);
    assert_eq!(found[0].rooms[0].amenities, "");
}

#[test]
fn http_catalog_room_content_malformed_fields_are_unavailable() {
    let mut bad_beds = hotel_json("hotel-1");
    bad_beds["roomContent"][0]["beds"] = json!(7);
    let mut bad_size = hotel_json("hotel-1");
    bad_size["roomContent"][0]["sizeSqm"] = json!(0);
    let mut bad_size_text = hotel_json("hotel-1");
    bad_size_text["roomContent"][0]["sizeSqm"] = json!("big");
    let mut bad_amenities = hotel_json("hotel-1");
    bad_amenities["roomContent"][0]["amenities"] = json!(["wifi"]);
    for broken in [bad_beds, bad_size, bad_size_text, bad_amenities] {
        let rec = Rec::new(200, &data_body(json!([broken])));
        assert_eq!(
            run(port(rec).catalog()),
            Err(BookingError::Unavailable(
                "invalid booking response".to_owned()
            ))
        );
    }
}

#[test]
fn media_href_rules_hold() {
    assert_eq!(
        media_href("acme", "img-1").as_deref(),
        Some("/api/public/holdings/acme/media-publications/img-1/content")
    );
    assert_eq!(
        media_href("acme", "img/1").as_deref(),
        Some("/api/public/holdings/acme/media-publications/img%2F1/content")
    );
    assert_eq!(media_href("", "img-1"), None);
    assert_eq!(media_href("acme", ""), None);
    assert_eq!(media_href("has space", "img-1"), None);
    assert_eq!(media_href("acme", "img\t1"), None);
    assert_eq!(media_href("acme", &"x".repeat(201)), None);
}

#[test]
fn room_content_lookup_and_line_follow_type() {
    let hotel = sample_hotel("hotel-1");
    let room = room_content_of(&hotel, "deluxe").expect("room content");
    assert_eq!(room.description, "Sea view");
    assert_eq!(content_line(room), "King bed · 32 m² · Sea-view balcony");
    assert!(room_content_of(&hotel, "suite").is_none());
    let bare = RoomContent {
        beds: String::new(),
        size_sqm: Some(18),
        amenities: String::new(),
        ..room.clone()
    };
    assert_eq!(content_line(&bare), "18 m²");
    let empty = RoomContent {
        beds: String::new(),
        size_sqm: None,
        amenities: String::new(),
        ..room.clone()
    };
    assert_eq!(content_line(&empty), "");
}

#[test]
fn plus_days_rules_hold() {
    assert_eq!(plus_days("2026-11-01", 0).as_deref(), Some("2026-11-01"));
    assert_eq!(plus_days("2026-11-01", 1).as_deref(), Some("2026-11-02"));
    assert_eq!(plus_days("2026-11-01", -1).as_deref(), Some("2026-10-31"));
    assert_eq!(plus_days("2024-02-28", 1).as_deref(), Some("2024-02-29"));
    assert_eq!(plus_days("2026-02-28", 1).as_deref(), Some("2026-03-01"));
    assert_eq!(plus_days("2026-12-31", 1).as_deref(), Some("2027-01-01"));
    assert_eq!(plus_days("2026-01-01", -1).as_deref(), Some("2025-12-31"));
    assert_eq!(plus_days("2026-11-03", -1).as_deref(), Some("2026-11-02"));
    assert_eq!(plus_days("not-a-date", 1), None);
    assert_eq!(plus_days("2026-02-30", 1), None);
    assert_eq!(plus_days("", 1), None);
}

#[test]
fn edit_bounds_shorten_only_rules_hold() {
    let managed = Mock::sample().managed;
    let room = &managed.rooms[0];
    let rate = &managed.editable_rates[0];
    for (arrival, departure) in [
        ("2026-11-01", "2026-11-03"),
        ("2026-11-02", "2026-11-03"),
        ("2026-11-01", "2026-11-02"),
    ] {
        let edit = edit_of(room, rate, arrival, departure).expect("edit");
        assert_eq!(check_edit_bounds(room, &edit, false), Ok(()), "{arrival} {departure}");
        assert_eq!(check_edit_bounds(room, &edit, true), Ok(()), "{arrival} {departure}");
    }
    for (arrival, departure) in [
        ("2026-10-31", "2026-11-03"),
        ("2026-11-01", "2026-11-04"),
        ("2026-10-31", "2026-11-04"),
    ] {
        let edit = edit_of(room, rate, arrival, departure).expect("edit");
        assert!(
            matches!(
                check_edit_bounds(room, &edit, false),
                Err(BookingError::Invalid(_))
            ),
            "{arrival} {departure}"
        );
        assert_eq!(check_edit_bounds(room, &edit, true), Ok(()), "{arrival} {departure}");
    }
    let cancel = EditRoom {
        stay_id: room.id.clone(),
        room: None,
    };
    assert_eq!(check_edit_bounds(room, &cancel, false), Ok(()));
    assert_eq!(check_edit_bounds(room, &cancel, true), Ok(()));
}

#[test]
fn edit_bounds_shortened_edit_reaches_change_quote() {
    let mock = Mock::sample();
    let managed = &mock.managed;
    let shortened = edit_of(
        &managed.rooms[0],
        &managed.editable_rates[0],
        "2026-11-02",
        "2026-11-03",
    )
    .expect("shortened edit");
    assert_eq!(
        check_edit_bounds(&managed.rooms[0], &shortened, false),
        Ok(())
    );
    let grant = run(mock.change_quote("mgmt-1", ChangeKind::Change, &[shortened]))
        .expect("change quote");
    assert_eq!(grant.token, "prop-1.sig");
    assert_eq!(
        run(mock.change_quote("other", ChangeKind::Change, &[edit_room()])),
        Err(BookingError::Unauthorized)
    );
    let extended = edit_of(
        &managed.rooms[0],
        &managed.editable_rates[0],
        "2026-10-31",
        "2026-11-03",
    )
    .expect("extended edit");
    assert!(matches!(
        check_edit_bounds(&managed.rooms[0], &extended, false),
        Err(BookingError::Invalid(_))
    ));
    assert_eq!(
        check_edit_bounds(&managed.rooms[0], &extended, true),
        Ok(())
    );
}

#[test]
fn refund_label_rules_hold() {
    assert_eq!(refund_label("requested"), "Awaiting independent approval");
    assert_eq!(refund_label("requires_action"), "Waiting for bank details");
    assert_eq!(refund_label("processing"), "Refund in progress");
    assert_eq!(refund_label("succeeded"), "Refund completed");
    assert_eq!(
        refund_label("failed"),
        "Refund failed; hotel review required"
    );
    assert_eq!(refund_label("approved"), "Refund approved");
    assert_eq!(
        refund_label(""),
        "Refund status unknown; hotel review required"
    );
    assert_eq!(
        refund_label("rejected"),
        "Refund status unknown; hotel review required"
    );
    assert_eq!(
        refund_label("weird"),
        "Refund status unknown; hotel review required"
    );
}

#[test]
fn doc_date_rules_hold() {
    assert_eq!(doc_date(1793200000000), "2026-10-28");
    assert_eq!(doc_date(86_400_000), "1970-01-02");
    assert_eq!(doc_date(1), "1970-01-01");
    assert_eq!(doc_date(0), "");
    assert_eq!(doc_date(-1), "");
}

#[test]
fn http_409_maps_to_conflict_and_400_422_stay_invalid() {
    let conflict = Rec::new(
        409,
        &err_body("PMS_VERSION_CONFLICT", "Booking changed since this proposal"),
    );
    assert_eq!(
        run(port(conflict).reserve(&reserve_in(), KEY)),
        Err(BookingError::Conflict(
            "Booking changed since this proposal".to_owned()
        ))
    );
    let conflict_confirm = Rec::new(
        409,
        &err_body("PMS_VERSION_CONFLICT", "Proposal is stale"),
    );
    assert_eq!(
        run(port(conflict_confirm).change_confirm(
            "mgmt-1",
            ChangeKind::Change,
            "prop-1.sig",
            2,
            KEY,
            "res-1",
            "BKG-1"
        )),
        Err(BookingError::Conflict("Proposal is stale".to_owned()))
    );
    let conflict_cancel = Rec::new(
        409,
        &err_body("PMS_VERSION_CONFLICT", "Booking changed"),
    );
    assert_eq!(
        run(port(conflict_cancel).cancel_booking(
            "mgmt-1",
            "cancel-key-1",
            2,
            "res-1",
            "BKG-1"
        )),
        Err(BookingError::Conflict("Booking changed".to_owned()))
    );
    for status in [400, 422] {
        let invalid = Rec::new(status, &err_body("PMS_BAD_REQUEST", "Check the request"));
        assert_eq!(
            run(port(invalid).reserve(&reserve_in(), KEY)),
            Err(BookingError::Invalid("Check the request".to_owned()))
        );
    }
}

#[test]
fn http_payment_and_manage_reject_unknown_states_and_amounts() {
    let bad_response = BookingError::Unavailable("invalid booking response".to_owned());
    let mut empty_refund = payment_json(Value::Null, json!("mgmt-1"));
    empty_refund["refundState"] = json!("");
    let mut weird_refund = payment_json(Value::Null, json!("mgmt-1"));
    weird_refund["refundState"] = json!("rejected");
    let mut paid_state = payment_json(Value::Null, json!("mgmt-1"));
    paid_state["state"] = json!("paid");
    let mut weird_payment = payment_json(Value::Null, json!("mgmt-1"));
    weird_payment["paymentState"] = json!("unknown");
    let mut empty_number = payment_json(Value::Null, json!("mgmt-1"));
    empty_number["number"] = json!("");
    for data in [
        empty_refund,
        weird_refund,
        paid_state,
        weird_payment,
        empty_number,
    ] {
        let rec = Rec::new(200, &data_body(data));
        assert_eq!(
            run(port(rec).payment_status("pay-1.sig", None)),
            Err(bad_response.clone())
        );
    }
    let mut managed_weird_state = managed_json();
    managed_weird_state["state"] = json!("weird");
    let mut managed_weird_payment = managed_json();
    managed_weird_payment["paymentState"] = json!("unknown");
    let mut managed_bad_version = managed_json();
    managed_bad_version["version"] = json!(0);
    let mut managed_negative_total = managed_json();
    managed_negative_total["total"] = json!(-1);
    let mut managed_negative_due = managed_json();
    managed_negative_due["dueAtHotel"] = json!(-1);
    let mut managed_bad_refund_state = managed_json();
    managed_bad_refund_state["refundState"] = json!("weird");
    let mut managed_empty_refund_state = managed_json();
    managed_empty_refund_state["refundState"] = json!("");
    let mut managed_bad_refund_row = managed_json();
    managed_bad_refund_row["refunds"][0]["state"] = json!("weird");
    let mut managed_negative_refund = managed_json();
    managed_negative_refund["refunds"][0]["amount_minor"] = json!(-1);
    let mut managed_bad_room_state = managed_json();
    managed_bad_room_state["rooms"][0]["state"] = json!("weird");
    for data in [
        managed_weird_state,
        managed_weird_payment,
        managed_bad_version,
        managed_negative_total,
        managed_negative_due,
        managed_bad_refund_state,
        managed_empty_refund_state,
        managed_bad_refund_row,
        managed_negative_refund,
        managed_bad_room_state,
    ] {
        let rec = Rec::new(200, &data_body(data));
        assert_eq!(
            run(port(rec).manage("mgmt-1")),
            Err(bad_response.clone())
        );
    }
    let mut receipt_bad_refund = receipt_json();
    receipt_bad_refund["refundState"] = json!("");
    let rec = Rec::new(200, &data_body(receipt_bad_refund));
    assert_eq!(
        run(port(rec).reserve(&reserve_in(), KEY)),
        Err(bad_response)
    );
}

#[test]
fn http_change_quote_negative_amounts_are_unavailable() {
    let bad_response = BookingError::Unavailable("invalid booking response".to_owned());
    let mut negative_fee = change_quote_json("change");
    negative_fee["proposal"]["fee"] = json!(-1);
    negative_fee["proposal"]["items"][0]["fee"] = json!(-1);
    let mut negative_due = change_quote_json("change");
    negative_due["proposal"]["dueNow"] = json!(-1);
    negative_due["proposal"]["items"][0]["dueNow"] = json!(-1);
    let mut negative_refund = change_quote_json("change");
    negative_refund["proposal"]["refund"] = json!(-1);
    negative_refund["proposal"]["items"][0]["refund"] = json!(-1);
    let mut negative_old = change_quote_json("change");
    negative_old["proposal"]["items"][0]["oldTotal"] = json!(-1);
    for data in [negative_fee, negative_due, negative_refund, negative_old] {
        let rec = Rec::new(200, &data_body(data));
        assert_eq!(
            run(port(rec).change_quote("mgmt-1", ChangeKind::Change, &[edit_room()])),
            Err(bad_response.clone())
        );
    }
}

#[test]
fn http_change_receipt_requires_paired_attempt_and_known_state() {
    let bad_response = BookingError::Unavailable("invalid booking response".to_owned());
    for body in [
        json!({"id": "res-1", "number": "BKG-1", "state": "payment_pending", "attemptToken": "pay-9.sig", "checkoutUrl": "https://checkout.stripe.com/c/pay/cs_2"}),
        json!({"id": "res-1", "number": "BKG-1", "state": "confirmed", "expiresAt": 1793600000}),
        json!({"id": "res-1", "number": "BKG-1", "state": "weird"}),
        json!({"id": "res-1", "number": "BKG-1", "state": "payment_pending", "attemptToken": "pay-9.sig", "expiresAt": 1793600000}),
        json!({"id": "res-1", "number": "BKG-1", "state": "confirmed", "attemptToken": "", "expiresAt": 1793600000}),
    ] {
        let rec = Rec::new(200, &data_body(body));
        assert_eq!(
            run(port(rec).change_confirm(
                "mgmt-1",
                ChangeKind::Change,
                "prop-1.sig",
                2,
                KEY,
                "res-1",
                "BKG-1"
            )),
            Err(bad_response.clone())
        );
    }
}

#[test]
fn http_change_receipt_state_must_match_kind() {
    let bad_response = BookingError::Unavailable("invalid booking response".to_owned());
    let receipt = |state: &str| {
        data_body(json!({"id": "res-1", "number": "BKG-1", "state": state}))
    };
    for state in ["cancelled", "expired", "refund_review"] {
        let rec = Rec::new(200, &receipt(state));
        assert_eq!(
            run(port(rec).change_confirm(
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
        let rec = Rec::new(200, &receipt(state));
        assert_eq!(
            run(port(rec).change_confirm(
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
        let rec = Rec::new(200, &receipt(state));
        assert_eq!(
            run(port(rec).cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")),
            Err(bad_response.clone()),
            "cancel {state}"
        );
    }
    let rec = Rec::new(200, &receipt("confirmed"));
    assert_eq!(
        run(port(rec).cancel_booking("mgmt-1", "cancel-key-1", 2, "res-1", "BKG-1")),
        Err(bad_response),
        "whole cancel confirmed"
    );
    let rec = Rec::new(200, &receipt("confirmed"));
    let partial = run(port(rec).change_confirm(
        "mgmt-1",
        ChangeKind::Cancel,
        "prop-1.sig",
        2,
        KEY,
        "res-1",
        "BKG-1",
    ))
    .expect("partial cancel");
    assert_eq!(partial.state, "confirmed");
}

#[test]
fn proposal_expired_rules_hold() {
    assert!(proposal_expired(100, 100));
    assert!(proposal_expired(99, 100));
    assert!(!proposal_expired(101, 100));
    assert!(!proposal_expired(100, 0));
}

#[test]
fn guest_manage_link_identity_matches_canonical_tenant_path() {
    for slug in ["acme", "globex"] {
        let href = guest_manage_href(slug).expect("tenant manage href");
        assert_eq!(href, format!("/book/{slug}/manage"));
        assert_eq!(href, directory_manage_href(slug));
        assert_eq!(href, format!("{}/manage", guest_brand_href(slug)));
        assert_eq!(guest_manage_href(slug).expect("repeat href"), href);
        assert_eq!(guest_slug(slug), Some(slug.to_owned()));
        let parts: Vec<&str> = href.split('/').collect();
        assert_eq!(parts, ["", "book", slug, "manage"]);
    }
    assert_ne!(
        guest_manage_href("acme").expect("acme href"),
        guest_manage_href("globex").expect("globex href")
    );
    assert_eq!(guest_slug(""), None);
    assert_eq!(guest_manage_href(""), None);
    assert_eq!(guest_brand_href(""), "/");
    assert_eq!(guest_brand_href("acme"), "/book/acme");
    assert_eq!(guest_brand_href("globex"), "/book/globex");
}

#[test]
fn guest_manage_link_never_carries_private_token_or_host() {
    let token = "mgmt-1.sig";
    let private = manage_href("acme", token);
    assert!(private.contains(token));
    for slug in ["acme", "globex"] {
        let href = guest_manage_href(slug).expect("tenant manage href");
        assert!(href.starts_with("/book/"));
        assert!(!href.starts_with("//"));
        assert!(!href.contains("://"));
        assert!(!href.contains('#'));
        assert!(!href.contains('?'));
        assert!(!href.contains(token));
        assert!(!href.contains("token"));
        assert!(!href.contains("attempt"));
        assert_ne!(href, private);
        assert_ne!(href, manage_href(slug, token));
    }
    assert!(!guest_manage_href("globex")
        .expect("globex href")
        .contains("acme"));
    assert_eq!(guest_manage_href(""), None);
}

#[test]
fn guest_manage_link_escapes_hostile_slug_to_one_tenant_segment() {
    for slug in [".", ".."] {
        assert_eq!(guest_slug(slug), None, "{slug}");
        assert_eq!(guest_manage_href(slug), None, "{slug}");
        assert_eq!(guest_brand_href(slug), "/", "{slug}");
    }
    assert_eq!(
        guest_manage_href("a b").expect("spaced slug href"),
        "/book/a%20b/manage"
    );
    assert_eq!(
        guest_manage_href("a/b").expect("slashed slug href"),
        "/book/a%2Fb/manage"
    );
    for slug in ["a#token=leak", "a?attempt=leak", "//evil.example", "a\\b"] {
        let href = guest_manage_href(slug).expect("hostile slug href");
        assert!(href.starts_with("/book/"), "{slug} -> {href}");
        assert!(!href.starts_with("//"), "{slug} -> {href}");
        assert!(!href.contains("://"), "{slug} -> {href}");
        assert!(!href.contains('#'), "{slug} -> {href}");
        assert!(!href.contains('?'), "{slug} -> {href}");
        assert!(!href.contains("#token"), "{slug} -> {href}");
        assert!(!href.contains("?attempt"), "{slug} -> {href}");
        assert!(!href.contains('\\'), "{slug} -> {href}");
        let parts: Vec<&str> = href.split('/').collect();
        assert_eq!(parts.len(), 4, "{slug} -> {href}");
        assert_eq!(parts[0], "");
        assert_eq!(parts[1], "book");
        assert_eq!(parts[3], "manage");
        assert_ne!(parts[2], "..");
        assert_ne!(parts[2], ".");
    }
}

#[test]
fn expired_manage_link_token_clears_and_never_resurrects() {
    let expired = "mgmt-expired.sig";
    let hash = format!("#token={expired}&from=pay");
    assert_eq!(hash_token(&hash), Some(expired.to_owned()));
    assert_eq!(
        manage_token("", Some(&hash), None),
        Some(expired.to_owned())
    );
    let bad = clear_on_reject(&BookingError::Unauthorized, Some(expired))
        .expect("expired token is cleared");
    assert_eq!(bad, expired);
    assert!(error_line(&BookingError::Unauthorized).contains("no longer valid"));
    let stripped = hash_without_token(&hash);
    assert_eq!(stripped, "from=pay");
    assert_eq!(hash_token(&format!("#{stripped}")), None);
    let mut stored = Some(expired.to_owned());
    if stored.as_deref() == Some(bad.as_str()) {
        stored = None;
    }
    assert_eq!(
        manage_token("", Some(&format!("#{stripped}")), stored.as_deref()),
        None
    );
    assert_eq!(manage_token("", None, None), None);
}

#[test]
fn manage_fragment_rejects_duplicate_empty_and_encoded_name_tokens() {
    assert_eq!(hash_token("#token=a&token=b"), None);
    assert_eq!(hash_token("#token="), None);
    assert_eq!(hash_token("#from=pay"), None);
    assert_eq!(hash_token("#TOKEN=mgmt-1.sig"), None);
    assert_eq!(
        hash_token("#%74oken=mgmt-1.sig"),
        Some("mgmt-1.sig".to_owned())
    );
    assert_eq!(
        manage_token("", Some("#token=a&token=b"), Some("stored-1")),
        Some("stored-1".to_owned())
    );
    assert_eq!(hash_without_token("#token=a&token=b&from=pay"), "from=pay");
    assert_eq!(hash_without_token("#token=mgmt-1.sig"), "");
}

#[test]
fn wrong_host_guest_link_borrows_no_token_from_other_tenant() {
    let token = "mgmt-acme.sig";
    assert_eq!(access_key("acme"), "booking-access:acme");
    assert_eq!(access_key("globex"), "booking-access:globex");
    assert_ne!(access_key("acme"), access_key("globex"));
    let mut storage: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    storage.insert(access_key("acme"), token.to_owned());
    let globex_stored = storage.get(&access_key("globex")).map(String::as_str);
    assert_eq!(globex_stored, None);
    assert_eq!(manage_token("", None, globex_stored), None);
    assert_eq!(manage_token("", Some("#from=pay"), globex_stored), None);
    let guest = guest_manage_href("globex").expect("guest manage href");
    assert_eq!(guest, "/book/globex/manage");
    assert!(!guest.contains("acme"));
    assert!(!guest.contains(token));
    assert!(!guest.contains('#'));
    let private = manage_href("acme", token);
    let fragment = private.split_once('#').expect("private fragment").1;
    assert_eq!(
        hash_token(&format!("#{fragment}")),
        Some(token.to_owned())
    );
    assert_eq!(hash_without_token(&format!("#{fragment}")), "");
}

#[test]
fn transient_manage_errors_keep_the_stored_token() {
    for error in [
        BookingError::Unavailable("down".to_owned()),
        BookingError::Conflict("stale".to_owned()),
        BookingError::Invalid("bad".to_owned()),
        BookingError::NotFound,
    ] {
        assert_eq!(clear_on_reject(&error, Some("mgmt-1")), None, "{error:?}");
    }
    assert_eq!(clear_on_reject(&BookingError::Unauthorized, None), None);
    assert_eq!(
        manage_token("", None, Some("mgmt-1")),
        Some("mgmt-1".to_owned())
    );
}

#[test]
fn http_change_quote_mismatched_item_quote_is_unavailable() {
    let bad = BookingError::Unavailable("invalid booking response".to_owned());
    let mut shifted = change_quote_json("change");
    shifted["proposal"]["items"][0]["quote"]["lines"][0]["arrival"] = json!("2026-11-02");
    assert_eq!(
        run(port(Rec::new(200, &data_body(shifted))).change_quote(
            "mgmt-1",
            ChangeKind::Change,
            &[edit_room()]
        )),
        Err(bad.clone())
    );
    let mut wrong_total = change_quote_json("change");
    wrong_total["proposal"]["items"][0]["newTotal"] = json!(299999);
    assert_eq!(
        run(port(Rec::new(200, &data_body(wrong_total))).change_quote(
            "mgmt-1",
            ChangeKind::Change,
            &[edit_room()]
        )),
        Err(bad.clone())
    );
    let mut unknown = change_quote_json("change");
    unknown["proposal"]["items"][0]["stayId"] = json!("room-9");
    assert_eq!(
        run(port(Rec::new(200, &data_body(unknown))).change_quote(
            "mgmt-1",
            ChangeKind::Change,
            &[edit_room()]
        )),
        Err(bad)
    );
}

#[test]
fn http_directory_dedupes_slugs_and_empty_window_reads_nothing() {
    let rec = Rec::new(200, &data_body(json!([hotel_json("hotel-1")])));
    let found = run(
        port(rec.clone())
            .with_directory_slugs(vec![
                "acme".to_owned(),
                "globex".to_owned(),
                "acme".to_owned(),
            ])
            .directory(),
    )
    .expect("directory read");
    assert_eq!(found.len(), 2);
    assert_eq!(rec.calls().len(), 2);
    let rec = Rec::new(200, &data_body(json!([hotel_json("hotel-1")])));
    let found = run(port(rec.clone()).with_directory_slugs(Vec::new()).directory())
        .expect("directory read");
    assert!(found.is_empty());
    assert!(rec.calls().is_empty());
}

#[test]
fn http_catalog_fractional_size_sqm_rounds_and_bounds() {
    let mut hotel = hotel_json("hotel-1");
    hotel["roomContent"][0]["sizeSqm"] = json!(42.5);
    let rec = Rec::new(200, &data_body(json!([hotel])));
    let found = run(port(rec).catalog()).expect("catalog read");
    assert_eq!(found[0].rooms[0].size_sqm, Some(43));
    let mut hotel = hotel_json("hotel-1");
    hotel["roomContent"][0]["sizeSqm"] = json!(10000.5);
    let rec = Rec::new(200, &data_body(json!([hotel])));
    assert_eq!(
        run(port(rec).catalog()),
        Err(BookingError::Unavailable(
            "invalid booking response".to_owned()
        ))
    );
}

#[test]
fn attempt_param_distinguishes_missing_valid_and_invalid() {
    assert_eq!(attempt_param(""), AttemptParam::Missing);
    assert_eq!(attempt_param("?x=1"), AttemptParam::Missing);
    assert_eq!(
        attempt_param("?attempt=pay-1.sig"),
        AttemptParam::Valid("pay-1.sig".to_owned())
    );
    assert_eq!(attempt_param("?attempt="), AttemptParam::Invalid);
    assert_eq!(attempt_param("?attempt=a&attempt=b"), AttemptParam::Invalid);
    assert_eq!(attempt_param("?attempt=has%20space"), AttemptParam::Invalid);
    assert_eq!(
        query_attempt("?attempt=pay-1.sig"),
        Some("pay-1.sig".to_owned())
    );
    assert_eq!(query_attempt("?attempt="), None);
    assert_eq!(query_attempt(""), None);
}

#[test]
fn empty_manage_fragment_token_clears_stored_access() {
    assert!(hash_clears_token("#token="));
    assert!(hash_clears_token("#from=pay&token="));
    assert!(!hash_clears_token("#token=mgmt-1"));
    assert!(!hash_clears_token("#from=pay"));
    assert_eq!(manage_token("", Some("#token="), Some("stored-1")), None);
    assert_eq!(
        manage_token("", Some("#from=pay&token="), Some("stored-1")),
        None
    );
    assert_eq!(
        manage_token("", Some("#from=pay"), Some("stored-1")),
        Some("stored-1".to_owned())
    );
}

#[test]
fn catalog_and_write_guards_follow_new_screen_rules() {
    assert!(catalog_denied(&BookingError::NotFound));
    assert!(!catalog_denied(&BookingError::Unauthorized));
    assert!(!catalog_denied(
        &BookingError::Unavailable("down".to_owned())
    ));
    assert!(show_search(false, true));
    assert!(!show_search(false, false));
    assert!(!show_search(true, true));
    assert!(show_record(true, false, false));
    assert!(!show_record(true, false, true));
    assert!(!show_record(true, true, false));
    assert!(!show_record(false, false, false));
    assert!(reserve_discard(
        &BookingError::Invalid("bad".to_owned()),
        false
    ));
    assert!(!reserve_discard(
        &BookingError::QuoteRejected("changed".to_owned()),
        false
    ));
    assert!(reserve_discard(
        &BookingError::QuoteRejected("changed".to_owned()),
        true
    ));
    assert!(!reserve_discard(
        &BookingError::Unavailable("down".to_owned()),
        false
    ));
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
}

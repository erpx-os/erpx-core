use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_client::{Context, Transport, TransportResponse};

use crate::port::{
    BookingEmail, BookingImage, BookingReadiness, BookingRoomContent, BookingSettings, BookingSettingsPage, Fut, HttpPmsPort,
    PmsError, PmsPort, PropertySettings, RateOption, Room, RoomPage, RoomTypeOption, SectionAction,
    SectionIntent, SettingsPage, Stay, StayPage, build_section_command, can_booking_retry_email,
    can_booking_save, can_rate_calendar, can_rate_save, can_room_type_save,
};
use crate::screens::{
    Settings, booking_email_row, booking_room_content, booking_room_drafts, failed_booking_emails,
    next_section_intent, public_rates, section_terms_changed,
};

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

fn intent(target_id: &str, action: SectionAction) -> SectionIntent {
    SectionIntent {
        target_id: target_id.to_owned(),
        action,
        key: "key-12345678".to_owned(),
    }
}

fn room_type_create() -> SectionAction {
    SectionAction::RoomTypeSave {
        id: None,
        name: "Deluxe King".to_owned(),
        capacity: 3,
        amenities: "Sea view".to_owned(),
    }
}

fn room_type_edit() -> SectionAction {
    SectionAction::RoomTypeSave {
        id: Some("rt1".to_owned()),
        name: "Deluxe King".to_owned(),
        capacity: 4,
        amenities: "Sea view, balcony".to_owned(),
    }
}

fn rate_save(id: Option<String>) -> SectionAction {
    SectionAction::RateSave {
        id,
        name: "Best flexible".to_owned(),
        type_id: "rt1".to_owned(),
        from: "2026-01-01".to_owned(),
        to: "2026-12-31".to_owned(),
        price_minor: 250_050,
        extra_adult_minor: 50_000,
        included_guests: 2,
        min_nights: 1,
        max_nights: 30,
        stop_sell: false,
        closed_arrival: false,
        closed_departure: true,
        market: "public".to_owned(),
        party_id: String::new(),
        package: "Breakfast".to_owned(),
        active: true,
    }
}

fn rate_calendar() -> SectionAction {
    SectionAction::RateCalendar {
        id: "rate1".to_owned(),
        from: "2026-02-01".to_owned(),
        to: "2026-02-28".to_owned(),
        price_minor: 300_000,
        stop_sell: true,
        closed_arrival: false,
        closed_departure: false,
    }
}

#[test]
fn setup_gates_match_server() {
    let configure = vec!["pms.configure".to_owned()];
    let frontdesk = vec!["pms.frontdesk".to_owned()];
    assert!(can_room_type_save(&configure, "open"));
    assert!(can_room_type_save(&configure, "setup"));
    assert!(!can_room_type_save(&configure, "closing"));
    assert!(!can_room_type_save(&frontdesk, "open"));
    assert!(!can_room_type_save(&[], "open"));
    assert!(can_rate_save(&configure, "open"));
    assert!(can_rate_save(&configure, "setup"));
    assert!(!can_rate_save(&configure, "closing"));
    assert!(!can_rate_save(&frontdesk, "setup"));
    assert!(can_rate_calendar(&configure, "open"));
    assert!(!can_rate_calendar(&configure, "setup"));
    assert!(!can_rate_calendar(&configure, "closing"));
    assert!(!can_rate_calendar(&frontdesk, "open"));
    assert!(!can_rate_calendar(&[], "open"));
}

#[test]
fn build_setup_commands_envelope_and_validation_hold() {
    let created = build_section_command("prop1", 1, None, &intent("", room_type_create()))
        .expect("room type create");
    assert_eq!(created["operation"], "room_type.save");
    assert_eq!(created["propertyId"], "prop1");
    assert_eq!(created["expectedVersion"], 1);
    assert_eq!(created["input"]["name"], "Deluxe King");
    assert_eq!(created["input"]["capacity"], 3);
    assert_eq!(created["input"]["amenities"], "Sea view");
    assert!(created["input"].get("id").is_none());

    let edited = build_section_command("prop1", 1, Some(2), &intent("rt1", room_type_edit()))
        .expect("room type edit");
    assert_eq!(edited["input"]["id"], "rt1");
    assert_eq!(edited["input"]["capacity"], 4);

    let rate = build_section_command("prop1", 1, None, &intent("", rate_save(None)))
        .expect("rate create");
    assert_eq!(rate["operation"], "rate.save");
    assert_eq!(rate["input"]["typeId"], "rt1");
    assert_eq!(rate["input"]["from"], "2026-01-01");
    assert_eq!(rate["input"]["to"], "2026-12-31");
    assert_eq!(rate["input"]["price"], 250_050);
    assert_eq!(rate["input"]["extraAdult"], 50_000);
    assert_eq!(rate["input"]["includedGuests"], 2);
    assert_eq!(rate["input"]["minNights"], 1);
    assert_eq!(rate["input"]["maxNights"], 30);
    assert_eq!(rate["input"]["closedDeparture"], true);
    assert_eq!(rate["input"]["market"], "public");
    assert_eq!(rate["input"]["package"], "Breakfast");
    assert_eq!(rate["input"]["active"], true);
    assert!(rate["input"].get("id").is_none());

    let calendar = build_section_command("prop1", 1, Some(2), &intent("rate1", rate_calendar()))
        .expect("rate calendar");
    assert_eq!(calendar["operation"], "rate.calendar");
    assert_eq!(calendar["input"]["id"], "rate1");
    assert_eq!(calendar["input"]["price"], 300_000);
    assert_eq!(calendar["input"]["stopSell"], true);

    let bad_type = build_section_command(
        "prop1",
        1,
        None,
        &intent(
            "",
            SectionAction::RoomTypeSave {
                id: None,
                name: "Deluxe".to_owned(),
                capacity: 51,
                amenities: String::new(),
            },
        ),
    );
    assert!(matches!(bad_type, Err(PmsError::Invalid(_))));

    let mut inverted = rate_save(Some("rate1".to_owned()));
    if let SectionAction::RateSave { to, .. } = &mut inverted {
        *to = "2025-12-31".to_owned();
    }
    let bad_rate = build_section_command("prop1", 1, Some(2), &intent("rate1", inverted));
    assert!(matches!(bad_rate, Err(PmsError::Invalid(_))));

    let mut short_max = rate_save(None);
    if let SectionAction::RateSave { max_nights, .. } = &mut short_max {
        *max_nights = 0;
    }
    let bad_nights = build_section_command("prop1", 1, None, &intent("", short_max));
    assert!(matches!(bad_nights, Err(PmsError::Invalid(_))));

    let mut bad_market = rate_save(None);
    if let SectionAction::RateSave { market, .. } = &mut bad_market {
        *market = "wholesale".to_owned();
    }
    let bad_market = build_section_command("prop1", 1, None, &intent("", bad_market));
    assert!(matches!(bad_market, Err(PmsError::Invalid(_))));

    let wide = SectionAction::RateCalendar {
        id: "rate1".to_owned(),
        from: "2026-01-01".to_owned(),
        to: "2028-01-01".to_owned(),
        price_minor: 100,
        stop_sell: false,
        closed_arrival: false,
        closed_departure: false,
    };
    let bad_span = build_section_command("prop1", 1, Some(2), &intent("rate1", wide));
    assert!(matches!(bad_span, Err(PmsError::Invalid(_))));

    let wrong_target =
        build_section_command("prop1", 1, Some(2), &intent("rate2", rate_calendar()));
    assert!(matches!(wrong_target, Err(PmsError::Invalid(_))));
}

#[test]
fn setup_intent_reuse_rules_hold() {
    let prev = intent("rate1", rate_calendar());
    let same = next_section_intent(Some(prev.clone()), "rate1", rate_calendar(), true)
        .expect("same terms reuse");
    assert_eq!(same, prev);
    let mut changed_action = rate_calendar();
    if let SectionAction::RateCalendar { price_minor, .. } = &mut changed_action {
        *price_minor = 310_000;
    }
    assert_eq!(
        next_section_intent(Some(prev.clone()), "rate1", changed_action.clone(), true),
        None
    );
    assert!(section_terms_changed(Some(&prev), "rate1", &changed_action, true));
    assert!(!section_terms_changed(Some(&prev), "rate1", &changed_action, false));
    let fresh = next_section_intent(Some(prev.clone()), "rate1", changed_action, false)
        .expect("certain change mints");
    assert_ne!(fresh.key, prev.key);
    assert_eq!(fresh.key.len(), 32);
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct RouteRec {
    log: Arc<Mutex<Calls>>,
    detail_body_text: String,
    post_status: u16,
    post_error_body: String,
    receipt_id: String,
    receipt_version: i64,
}

impl RouteRec {
    fn new(detail_body_text: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            detail_body_text: detail_body_text.to_owned(),
            post_status: 200,
            post_error_body: r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#.to_owned(),
            receipt_id: "rt1".to_owned(),
            receipt_version: 2,
        }
    }

    fn denied(detail_body_text: &str) -> Self {
        Self {
            post_status: 403,
            ..Self::new(detail_body_text)
        }
    }

    fn stale(detail_body_text: &str) -> Self {
        Self {
            post_status: 409,
            post_error_body: r#"{"error":{"code":"PMS_VERSION_CONFLICT","message":"Hotel data changed. Load the latest version and review again"}}"#
                .to_owned(),
            ..Self::new(detail_body_text)
        }
    }

    fn bad_receipt(detail_body_text: &str) -> Self {
        Self {
            receipt_version: 9,
            ..Self::new(detail_body_text)
        }
    }

    fn calls(&self) -> Calls {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for RouteRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        Ok(TransportResponse {
            status: 200,
            body: self.detail_body_text.clone(),
        })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        if self.post_status == 200 {
            return Ok(TransportResponse {
                status: 200,
                body: format!(
                    r#"{{"data":{{"id":"{}","propertyId":"prop1","version":{}}},"context":{{}}}}"#,
                    self.receipt_id, self.receipt_version
                ),
            });
        }
        Ok(TransportResponse {
            status: self.post_status,
            body: self.post_error_body.clone(),
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("unused".to_owned())
    }
}

fn http(rec: RouteRec) -> HttpPmsPort<RouteRec> {
    let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
    HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec).with_context(ctx)
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn setup_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"rt1","kind":"room_type","version":2,"updatedAt":100,"data":{"name":"Deluxe King","capacity":3,"amenities":"Sea view"}},{"id":"rate1","kind":"rate","version":2,"updatedAt":100,"data":{"name":"Best flexible","typeId":"rt1","active":true}}]},"defaultDate":"2026-01-01","permissions":["pms.configure"],"userId":"u1"},"context":{}}"#.to_owned()
}

#[test]
fn http_setup_actions_use_facts() {
    let rec = RouteRec::new(&setup_body());
    let port = http(rec.clone());
    run(port.section_action(&intent("", room_type_create()))).expect("room type create");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=setup"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"room_type.save""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""name":"Deluxe King""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""capacity":3"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));

    let rec = RouteRec::new(&setup_body());
    let mut edit_rec = rec.clone();
    edit_rec.receipt_id = "rate1".to_owned();
    let port = http(edit_rec.clone());
    run(port.section_action(&intent("rate1", rate_save(Some("rate1".to_owned())))))
        .expect("rate edit");
    let calls = edit_rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=detail&id=rate1"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"rate.save""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""id":"rate1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""price":250050"#), "{}", calls[1].0);
    let _ = rec;

    let rec = RouteRec::new(&setup_body());
    let mut cal_rec = rec.clone();
    cal_rec.receipt_id = "rate1".to_owned();
    let port = http(cal_rec.clone());
    run(port.section_action(&intent("rate1", rate_calendar()))).expect("rate calendar");
    let calls = cal_rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].0.contains(r#""operation":"rate.calendar""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""price":300000"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""stopSell":true"#), "{}", calls[1].0);
}

#[test]
fn http_setup_validation_posts_nothing() {
    let rec = RouteRec::new(&setup_body());
    let port = http(rec.clone());
    let bad = intent(
        "rt1",
        SectionAction::RoomTypeSave {
            id: Some("rt1".to_owned()),
            name: "Deluxe King".to_owned(),
            capacity: 0,
            amenities: String::new(),
        },
    );
    let err = run(port.section_action(&bad)).expect_err("must reject");
    assert!(matches!(err, PmsError::Invalid(_)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_setup_denied_maps_to_forbidden() {
    let rec = RouteRec::denied(&setup_body());
    let port = http(rec.clone());
    let err = run(port.section_action(&intent("", room_type_create()))).expect_err("must deny");
    assert_eq!(err, PmsError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.0.starts_with("POST "))
            .count(),
        1
    );
}

#[test]
fn http_setup_stale_version_posts_once() {
    let rec = RouteRec::stale(&setup_body());
    let port = http(rec.clone());
    let err = run(port.section_action(&intent("", room_type_create())))
        .expect_err("stale version must conflict");
    assert_eq!(
        err,
        PmsError::Conflict(
            "PMS_VERSION_CONFLICT: Hotel data changed. Load the latest version and review again"
                .to_owned()
        )
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[0].1.contains("view=setup"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"room_type.save""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.0.starts_with("POST "))
            .count(),
        1
    );
}

fn acked_receipt_conflict() -> PmsError {
    PmsError::Conflict(
        "the server accepted this change but the receipt could not be verified; nothing was resent. Reload the record to check whether it landed before trying again."
            .to_owned(),
    )
}

#[test]
fn http_setup_bad_receipt_is_acked_conflict() {
    let rec = RouteRec::bad_receipt(&setup_body());
    let port = http(rec);
    let err = run(port.section_action(&intent("", room_type_create()))).expect_err("bad receipt");
    assert_eq!(err, acked_receipt_conflict());
}

struct RenderPort {
    permissions: Vec<String>,
    property_state: String,
    emails: Vec<BookingEmail>,
}

fn settings_page(permissions: Vec<String>, property_state: &str) -> SettingsPage {
    SettingsPage {
        properties: Vec::new(),
        property: Some(PropertySettings {
            id: "prop1".to_owned(),
            branch_id: "b1".to_owned(),
            name: "Seaside Hotel".to_owned(),
            business_date: "2026-01-01".to_owned(),
            state: property_state.to_owned(),
            version: 3,
            country: "TH".to_owned(),
            currency: "THB".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
            check_in: "14:00".to_owned(),
            check_out: "12:00".to_owned(),
            cancellation_policy: String::new(),
            chart_id: String::new(),
            accounts: Vec::new(),
            tax_bps: 0,
            service_bps: 0,
            tax_inclusive: false,
            advance_tax: false,
            prepared_by: String::new(),
            approved_by: None,
            booking_fees_prepared: false,
            booking_fees_prepared_by: String::new(),
            online_prepared: false,
            online_prepared_by: String::new(),
        }),
        room_types: vec![RoomTypeOption {
            id: "rt1".to_owned(),
            name: "Deluxe King".to_owned(),
            capacity: 3,
        }],
        rooms: Vec::new(),
        rates: vec![RateOption {
            id: "rate1".to_owned(),
            name: "Best flexible".to_owned(),
            type_id: "rt1".to_owned(),
            active: true,
        }],
        readiness: Vec::new(),
        booking_readiness: BookingReadiness {
            email: false,
            accounting: false,
            online_accounting: false,
            fees: false,
            connect: false,
        },
        can_manage_setup: false,
        permissions,
        user_id: "u1".to_owned(),
        default_date: "2026-01-01".to_owned(),
    }
}

impl PmsPort for RenderPort {
    fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            Ok(RoomPage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_room<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Room>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_stays<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        Box::pin(async move {
            Ok(StayPage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_stay<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Stay>> {
        Box::pin(async move { Ok(None) })
    }

    fn get_settings<'a>(&'a self, _property_id: Option<&'a str>) -> Fut<'a, SettingsPage> {
        let page = settings_page(self.permissions.clone(), &self.property_state);
        Box::pin(async move { Ok(page) })
    }

    fn get_booking_settings<'a>(
        &'a self,
        _property_id: Option<&'a str>,
    ) -> Fut<'a, BookingSettingsPage> {
        Box::pin(async move {
            Ok(BookingSettingsPage {
                booking: BookingSettings {
                    published: true,
                    description: "Beach hotel".to_owned(),
                    address: "1 Shore Road".to_owned(),
                    contact_email: "stay@seaside.example".to_owned(),
                    contact_phone: "021234567".to_owned(),
                    cancellation_days: 2,
                    cancellation_time: "18:00".to_owned(),
                    images: vec![BookingImage {
                        publication_id: "pub1".to_owned(),
                        alt: "Pool".to_owned(),
                    }],
                    room_content: vec![BookingRoomContent {
                        type_id: "rt1".to_owned(),
                        description: "Sea view king".to_owned(),
                        images: Vec::new(),
                        beds: Some("King".to_owned()),
                        size_sqm: Some(42.5),
                        amenities: Some("Wi-Fi".to_owned()),
                    }],
                    rate_ids: vec!["rate1".to_owned()],
                },
                rate_markets: vec![("rate1".to_owned(), "public".to_owned())],
            })
        })
    }

    fn list_booking_emails<'a>(
        &'a self,
        _property_id: Option<&'a str>,
    ) -> Fut<'a, Vec<BookingEmail>> {
        let emails = self.emails.clone();
        Box::pin(async move { Ok(emails) })
    }
}

#[derive(Clone)]
struct RootProps {
    port: Arc<dyn PmsPort>,
    slug: String,
}

fn root(props: RootProps) -> Element {
    Settings(props.port, props.slug)
}

fn mutation_text(mutations: &Mutations) -> String {
    let mut out = String::new();
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                if !value.starts_with(".pms-root") {
                    out.push_str(value);
                    out.push('\n');
                }
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => {
                out.push_str(value);
                out.push('\n');
            }
            _ => {}
        }
    }
    out
}

fn render_text(mut dom: VirtualDom) -> String {
    let mut out = String::new();
    out.push_str(&mutation_text(&dom.rebuild_to_vec()));
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        out.push_str(&mutation_text(&mutations));
        if done {
            break;
        }
    }
    out
}

fn failed_email() -> BookingEmail {
    BookingEmail {
        id: "em1".to_owned(),
        reservation_id: "res1".to_owned(),
        state: "failed".to_owned(),
        attempts: 3,
        last_error: "SMTP_DOWN".to_owned(),
    }
}

fn settings_text(permissions: Vec<String>, property_state: &str) -> String {
    settings_text_with(vec![failed_email()], permissions, property_state)
}

fn settings_text_with(
    emails: Vec<BookingEmail>,
    permissions: Vec<String>,
    property_state: &str,
) -> String {
    let port: Arc<dyn PmsPort> = Arc::new(RenderPort {
        permissions,
        property_state: property_state.to_owned(),
        emails,
    });
    let dom = VirtualDom::new_with_props(root, RootProps {
        port,
        slug: "acme".to_owned(),
    });
    render_text(dom)
}

#[test]
fn rendered_settings_setup_forms_by_role() {
    let allowed = settings_text(vec!["pms.configure".to_owned()], "open");
    assert!(allowed.contains("Add room type"), "{allowed}");
    assert!(allowed.contains("Save room type"), "{allowed}");
    assert!(allowed.contains("Deluxe King"), "{allowed}");
    assert!(allowed.contains("Add rate"), "{allowed}");
    assert!(allowed.contains("Save rate"), "{allowed}");
    assert!(allowed.contains("Best flexible"), "{allowed}");
    assert!(allowed.contains("Set calendar price"), "{allowed}");

    let setup = settings_text(vec!["pms.configure".to_owned()], "setup");
    assert!(setup.contains("Add rate"), "{setup}");
    assert!(
        setup.contains("Setting calendar prices needs the configure permission"),
        "{setup}"
    );

    let denied = settings_text(vec!["pms.frontdesk".to_owned()], "open");
    assert!(denied.contains("Add room type"), "{denied}");
    assert!(
        denied.contains("Saving room types needs the configure permission"),
        "{denied}"
    );
    assert!(
        denied.contains("Saving rates needs the configure permission"),
        "{denied}"
    );
    assert!(
        denied.contains("Setting calendar prices needs the configure permission"),
        "{denied}"
    );
    assert!(allowed.contains("Guest booking website"), "{allowed}");
    assert!(allowed.contains("Save booking website settings"), "{allowed}");
    assert!(allowed.contains("Beach hotel"), "{allowed}");
    assert!(
        denied.contains("Booking website settings need the configure permission"),
        "{denied}"
    );
}

fn booking_save() -> SectionAction {
    SectionAction::BookingSave {
        published: false,
        description: "Seaside hotel on the bay".to_owned(),
        address: "1 Shore Road".to_owned(),
        contact_email: "stay@seaside.example".to_owned(),
        contact_phone: "021234567".to_owned(),
        cancellation_days: 1,
        cancellation_time: "18:00".to_owned(),
        images: vec![BookingImage {
            publication_id: "pub1".to_owned(),
            alt: "Pool".to_owned(),
        }],
        room_content: vec![BookingRoomContent {
            type_id: "rt1".to_owned(),
            description: "Sea view king".to_owned(),
            images: Vec::new(),
            beds: Some("King".to_owned()),
            size_sqm: Some(42.5),
            amenities: Some("Wi-Fi".to_owned()),
        }],
        rate_ids: vec!["rate1".to_owned()],
    }
}

#[test]
fn booking_gates_match_server() {
    let configure = vec!["pms.configure".to_owned()];
    let frontdesk = vec!["pms.frontdesk".to_owned()];
    assert!(can_booking_save(&configure, "open"));
    assert!(can_booking_save(&configure, "setup"));
    assert!(!can_booking_save(&configure, "closing"));
    assert!(!can_booking_save(&frontdesk, "open"));
    assert!(!can_booking_save(&[], "open"));
}

#[test]
fn build_booking_save_command_holds() {
    let saved = build_section_command("prop1", 1, None, &intent("", booking_save()))
        .expect("booking save");
    assert_eq!(saved["operation"], "booking.save");
    assert_eq!(saved["propertyId"], "prop1");
    assert_eq!(saved["expectedVersion"], 1);
    assert_eq!(saved["input"]["published"], false);
    assert_eq!(saved["input"]["description"], "Seaside hotel on the bay");
    assert_eq!(saved["input"]["contactEmail"], "stay@seaside.example");
    assert_eq!(saved["input"]["cancellationDays"], 1);
    assert_eq!(saved["input"]["cancellationTime"], "18:00");
    assert_eq!(saved["input"]["images"][0]["publicationId"], "pub1");
    assert_eq!(saved["input"]["images"][0]["alt"], "Pool");
    assert_eq!(saved["input"]["roomContent"][0]["typeId"], "rt1");
    assert_eq!(saved["input"]["roomContent"][0]["description"], "Sea view king");
    assert_eq!(saved["input"]["roomContent"][0]["sizeSqm"], 42.5);
    assert_eq!(saved["input"]["rateIds"][0], "rate1");

    let mut long_intro = booking_save();
    if let SectionAction::BookingSave { description, .. } = &mut long_intro {
        *description = "d".repeat(2500);
    }
    assert!(build_section_command("prop1", 1, None, &intent("", long_intro)).is_ok());

    let rejects = |action: SectionAction| {
        assert!(matches!(
            build_section_command("prop1", 1, None, &intent("", action)),
            Err(PmsError::Invalid(_))
        ));
    };
    let mut empty_desc = booking_save();
    if let SectionAction::BookingSave { description, .. } = &mut empty_desc {
        description.clear();
    }
    rejects(empty_desc);
    let mut long_address = booking_save();
    if let SectionAction::BookingSave { address, .. } = &mut long_address {
        *address = "a".repeat(501);
    }
    rejects(long_address);
    let mut bad_email = booking_save();
    if let SectionAction::BookingSave { contact_email, .. } = &mut bad_email {
        *contact_email = "not-an-email".to_owned();
    }
    rejects(bad_email);
    let mut long_phone = booking_save();
    if let SectionAction::BookingSave { contact_phone, .. } = &mut long_phone {
        *contact_phone = "1".repeat(81);
    }
    rejects(long_phone);
    for days in [-1, 366] {
        let mut bad_days = booking_save();
        if let SectionAction::BookingSave { cancellation_days, .. } = &mut bad_days {
            *cancellation_days = days;
        }
        rejects(bad_days);
    }
    for time in ["24:00", "18:60", "18:5", "6pm"] {
        let mut bad_time = booking_save();
        if let SectionAction::BookingSave { cancellation_time, .. } = &mut bad_time {
            *cancellation_time = time.to_owned();
        }
        rejects(bad_time);
    }
    let mut many_images = booking_save();
    if let SectionAction::BookingSave { images, .. } = &mut many_images {
        *images = (0..13)
            .map(|index| BookingImage {
                publication_id: format!("pub{index}"),
                alt: "Alt".to_owned(),
            })
            .collect();
    }
    rejects(many_images);
    let mut blank_alt = booking_save();
    if let SectionAction::BookingSave { images, .. } = &mut blank_alt {
        images[0].alt = "  ".to_owned();
    }
    rejects(blank_alt);
    let mut empty_room_desc = booking_save();
    if let SectionAction::BookingSave { room_content, .. } = &mut empty_room_desc {
        room_content[0].description = String::new();
    }
    rejects(empty_room_desc);
    let mut long_beds = booking_save();
    if let SectionAction::BookingSave { room_content, .. } = &mut long_beds {
        room_content[0].beds = Some("b".repeat(201));
    }
    rejects(long_beds);
    for size in [0.0, -1.0, 10_001.0, f64::NAN] {
        let mut bad_size = booking_save();
        if let SectionAction::BookingSave { room_content, .. } = &mut bad_size {
            room_content[0].size_sqm = Some(size);
        }
        rejects(bad_size);
    }
    let mut bad_rate = booking_save();
    if let SectionAction::BookingSave { rate_ids, .. } = &mut bad_rate {
        rate_ids[0] = String::new();
    }
    rejects(bad_rate);
    let mut many_rates = booking_save();
    if let SectionAction::BookingSave { rate_ids, .. } = &mut many_rates {
        *rate_ids = (0..201).map(|index| format!("rate{index}")).collect();
    }
    rejects(many_rates);
}

#[test]
fn booking_helpers_filter_and_include() {
    let rates = vec![
        RateOption {
            id: "rate1".to_owned(),
            name: "Best flexible".to_owned(),
            type_id: "rt1".to_owned(),
            active: true,
        },
        RateOption {
            id: "rate2".to_owned(),
            name: "Company".to_owned(),
            type_id: "rt2".to_owned(),
            active: true,
        },
    ];
    let markets = vec![
        ("rate1".to_owned(), "public".to_owned()),
        ("rate2".to_owned(), "company".to_owned()),
    ];
    let public = public_rates(&rates, &markets);
    assert_eq!(public.len(), 1);
    assert_eq!(public[0].id, "rate1");

    let booking = BookingSettings {
        room_content: vec![BookingRoomContent {
            type_id: "rt1".to_owned(),
            description: "Stored".to_owned(),
            images: vec![BookingImage {
                publication_id: "pub9".to_owned(),
                alt: "Room".to_owned(),
            }],
            beds: None,
            size_sqm: None,
            amenities: None,
        }],
        ..BookingSettings::default()
    };
    let types = vec![
        RoomTypeOption {
            id: "rt1".to_owned(),
            name: "Deluxe".to_owned(),
            capacity: 2,
        },
        RoomTypeOption {
            id: "rt2".to_owned(),
            name: "Twin".to_owned(),
            capacity: 2,
        },
    ];
    let drafts = booking_room_drafts(&booking, &types);
    assert_eq!(drafts[0].description, "Stored");
    assert!(drafts[1].description.is_empty());

    let kept = booking_room_content(&booking, &drafts, &rates, &[]).expect("stored kept");
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].images[0].publication_id, "pub9");

    let mut drafts = drafts;
    drafts[1].description = "New twin".to_owned();
    let both = booking_room_content(&booking, &drafts, &rates, &["rate1".to_owned()])
        .expect("stored plus selected");
    assert_eq!(both.len(), 1);
    let both = booking_room_content(&booking, &drafts, &rates, &["rate2".to_owned()])
        .expect("stored plus company type still by rate id");
    assert_eq!(both.len(), 2);

    let mut bad_size = booking_room_drafts(&booking, &types);
    bad_size[0].size_text = "huge".to_owned();
    assert!(booking_room_content(&booking, &bad_size, &rates, &[]).is_err());
}

fn booking_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB","taxBps":700,"serviceBps":1000,"booking":{"published":true,"description":"Beach hotel","address":"1 Shore Road","contactEmail":"stay@seaside.example","contactPhone":"021234567","cancellationDays":2,"cancellationTime":"18:00","images":[{"publicationId":"pub1","alt":"Pool"}],"roomContent":[{"typeId":"rt1","description":"Sea view king","beds":"King","sizeSqm":42.5,"amenities":"Wi-Fi"}],"rateIds":["rate1","rate1"]}}},"records":[{"id":"rt1","kind":"room_type","version":2,"updatedAt":100,"data":{"name":"Deluxe King","capacity":3,"amenities":"Sea view"}},{"id":"rate1","kind":"rate","version":2,"updatedAt":100,"data":{"name":"Best flexible","typeId":"rt1","market":"public","active":true}}]},"defaultDate":"2026-01-01","permissions":["pms.configure"],"userId":"u1"},"context":{}}"#.to_owned()
}

#[test]
fn http_booking_settings_parse_and_save() {
    let rec = RouteRec::new(&booking_body());
    let port = http(rec.clone());
    let page = run(port.get_booking_settings(None)).expect("booking parse");
    let booking = page.booking;
    assert!(booking.published);
    assert_eq!(booking.description, "Beach hotel");
    assert_eq!(booking.cancellation_days, 2);
    assert_eq!(booking.images[0].publication_id, "pub1");
    assert_eq!(booking.room_content[0].size_sqm, Some(42.5));
    assert_eq!(booking.rate_ids, vec!["rate1".to_owned()]);
    assert_eq!(
        page.rate_markets,
        vec![("rate1".to_owned(), "public".to_owned())]
    );

    let rec = RouteRec::new(&booking_body());
    let mut save_rec = rec.clone();
    save_rec.receipt_id = "prop1".to_owned();
    let port = http(save_rec.clone());
    run(port.section_action(&intent("", booking_save()))).expect("booking save post");
    let calls = save_rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=setup"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"booking.save""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""contactEmail":"stay@seaside.example""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""sizeSqm":42.5"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let _ = rec;

    let rec = RouteRec::denied(&booking_body());
    let port = http(rec);
    let err = run(port.section_action(&intent("", booking_save()))).expect_err("must deny");
    assert_eq!(err, PmsError::Forbidden);

    let rec = RouteRec::new(&booking_body());
    let mut wrong_rec = rec.clone();
    wrong_rec.receipt_id = "other".to_owned();
    let port = http(wrong_rec);
    let err = run(port.section_action(&intent("", booking_save()))).expect_err("bad receipt");
    assert_eq!(err, acked_receipt_conflict());
}

fn booking_retry(email_id: &str) -> SectionAction {
    SectionAction::BookingRetryEmail {
        email_id: email_id.to_owned(),
    }
}

#[test]
fn booking_retry_gates_match_server() {
    let configure = vec!["pms.configure".to_owned()];
    let frontdesk = vec!["pms.frontdesk".to_owned()];
    assert!(can_booking_retry_email(&configure, "open", "failed"));
    assert!(!can_booking_retry_email(&configure, "setup", "failed"));
    assert!(!can_booking_retry_email(&configure, "closing", "failed"));
    assert!(!can_booking_retry_email(&configure, "open", "pending"));
    assert!(!can_booking_retry_email(&configure, "open", "sent"));
    assert!(!can_booking_retry_email(&frontdesk, "open", "failed"));
    assert!(!can_booking_retry_email(&[], "open", "failed"));

    let pending = BookingEmail {
        id: "em2".to_owned(),
        reservation_id: "res2".to_owned(),
        state: "pending".to_owned(),
        attempts: 0,
        last_error: String::new(),
    };
    let failed = failed_booking_emails(&[pending.clone(), failed_email()]);
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].id, "em1");
    let row = booking_email_row(&failed[0]);
    assert_eq!(row.id, "em1");
    assert_eq!(row.title, "res1");
    assert!(row.sub.contains("failed"), "{}", row.sub);
    assert!(row.sub.contains("3 attempt(s)"), "{}", row.sub);
    assert!(row.sub.contains("SMTP_DOWN"), "{}", row.sub);
    assert_eq!(booking_email_row(&pending).title, "res2");
}

#[test]
fn build_booking_retry_command_holds() {
    let retry = build_section_command("prop1", 1, None, &intent("em1", booking_retry("em1")))
        .expect("booking retry");
    assert_eq!(retry["operation"], "booking.retry_email");
    assert_eq!(retry["propertyId"], "prop1");
    assert_eq!(retry["expectedVersion"], 1);
    assert_eq!(retry["input"]["id"], "em1");

    let rejects = |target: &str, action: SectionAction| {
        assert!(matches!(
            build_section_command("prop1", 1, None, &intent(target, action)),
            Err(PmsError::Invalid(_))
        ));
    };
    rejects("em1", booking_retry(""));
    rejects("em1", booking_retry("em2"));
    rejects("", booking_retry("em1"));
    rejects("em1", booking_retry(&"e".repeat(129)));
    rejects("em1", booking_retry("em\u{0007}1"));
}

fn booking_emails_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"rt1","kind":"room_type","version":2,"updatedAt":100,"data":{"name":"Deluxe King","capacity":3,"amenities":"Sea view"}}]},"defaultDate":"2026-01-01","permissions":["pms.configure"],"userId":"u1","bookingDelivery":[{"id":"em1","reservation_id":"res1","state":"failed","attempts":3,"last_error":"SMTP_DOWN"},{"id":"em2","reservationId":"res2","state":"pending","attempts":null,"lastError":null}]},"context":{}}"#.to_owned()
}

#[test]
fn http_booking_emails_parse_and_retry_posts() {
    let rec = RouteRec::new(&booking_emails_body());
    let port = http(rec.clone());
    let emails = run(port.list_booking_emails(None)).expect("booking emails parse");
    assert_eq!(emails.len(), 2);
    assert_eq!(emails[0].id, "em1");
    assert_eq!(emails[0].reservation_id, "res1");
    assert_eq!(emails[0].state, "failed");
    assert_eq!(emails[0].attempts, 3);
    assert_eq!(emails[0].last_error, "SMTP_DOWN");
    assert_eq!(emails[1].reservation_id, "res2");
    assert_eq!(emails[1].attempts, 0);
    assert_eq!(emails[1].last_error, "");
    assert!(rec.calls()[0].1.contains("view=setup"), "{}", rec.calls()[0].1);

    let rec = RouteRec::new(&setup_body());
    let port = http(rec);
    let emails = run(port.list_booking_emails(None)).expect("missing delivery is empty");
    assert!(emails.is_empty());

    let bad_body = booking_emails_body().replace(r#""attempts":3"#, r#""attempts":"three""#);
    let rec = RouteRec::new(&bad_body);
    let port = http(rec);
    let err = run(port.list_booking_emails(None)).expect_err("malformed attempts");
    assert!(matches!(err, PmsError::Unavailable(_)), "{err:?}");

    let rec = RouteRec::new(&booking_emails_body());
    let mut retry_rec = rec.clone();
    retry_rec.receipt_id = "prop1".to_owned();
    let port = http(retry_rec.clone());
    run(port.section_action(&intent("em1", booking_retry("em1")))).expect("booking retry post");
    let calls = retry_rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=setup"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"booking.retry_email""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""input":{"id":"em1"}"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let _ = rec;

    let rec = RouteRec::denied(&booking_emails_body());
    let mut denied_rec = rec.clone();
    denied_rec.receipt_id = "prop1".to_owned();
    let port = http(denied_rec);
    let err = run(port.section_action(&intent("em1", booking_retry("em1")))).expect_err("must deny");
    assert_eq!(err, PmsError::Forbidden);

    let rec = RouteRec::new(&booking_emails_body());
    let port = http(rec);
    let err = run(port.section_action(&intent("em1", booking_retry("em1")))).expect_err("bad receipt");
    assert_eq!(err, acked_receipt_conflict());
}

#[test]
fn rendered_booking_email_retry_by_role() {
    let allowed = settings_text(vec!["pms.configure".to_owned()], "open");
    assert!(allowed.contains("Booking emails"), "{allowed}");
    assert!(allowed.contains("res1"), "{allowed}");
    assert!(allowed.contains("SMTP_DOWN"), "{allowed}");
    assert!(allowed.contains("Retry email"), "{allowed}");

    let denied = settings_text(vec!["pms.frontdesk".to_owned()], "open");
    assert!(
        denied.contains("Retrying a booking email needs the configure permission"),
        "{denied}"
    );

    let setup = settings_text(vec!["pms.configure".to_owned()], "setup");
    assert!(
        setup.contains("Retrying a booking email is available while the hotel is open"),
        "{setup}"
    );

    let pending = BookingEmail {
        id: "em2".to_owned(),
        reservation_id: "res2".to_owned(),
        state: "pending".to_owned(),
        attempts: 0,
        last_error: String::new(),
    };
    let waiting = settings_text_with(
        vec![pending],
        vec!["pms.configure".to_owned()],
        "open",
    );
    assert!(waiting.contains("Booking emails"), "{waiting}");
    assert!(
        waiting.contains("This booking email has not failed, so there is nothing to retry"),
        "{waiting}"
    );
    assert!(!waiting.contains("Retry email"), "{waiting}");
}

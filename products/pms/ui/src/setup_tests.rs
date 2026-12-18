use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_client::{Context, Transport, TransportResponse};

use crate::port::{
    BookingReadiness, Fut, HttpPmsPort, PmsError, PmsPort, PropertySettings, RateOption, Room,
    RoomPage, RoomTypeOption, SectionAction, SectionIntent, SettingsPage, Stay, StayPage,
    build_section_command, can_rate_calendar, can_rate_save, can_room_type_save,
};
use crate::screens::{Settings, next_section_intent, section_terms_changed};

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
    receipt_id: String,
    receipt_version: i64,
}

impl RouteRec {
    fn new(detail_body_text: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            detail_body_text: detail_body_text.to_owned(),
            post_status: 200,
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
            body: r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#.to_owned(),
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
    let port = http(rec);
    let err = run(port.section_action(&intent("", room_type_create()))).expect_err("must deny");
    assert_eq!(err, PmsError::Forbidden);
}

#[test]
fn http_setup_bad_receipt_is_unavailable() {
    let rec = RouteRec::bad_receipt(&setup_body());
    let port = http(rec);
    let err = run(port.section_action(&intent("", room_type_create()))).expect_err("bad receipt");
    assert!(matches!(err, PmsError::Unavailable(_)), "{err:?}");
}

struct RenderPort {
    permissions: Vec<String>,
    property_state: String,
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

fn settings_text(permissions: Vec<String>, property_state: &str) -> String {
    let port: Arc<dyn PmsPort> = Arc::new(RenderPort {
        permissions,
        property_state: property_state.to_owned(),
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
}

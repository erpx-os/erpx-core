use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::port::{
    AccountFilter, Fut, GuestAccountPage, GuestOption, HttpPmsPort, PmsError, PmsPort, RateOption,
    Reservation, ReservationDetail, Room, RoomPage, RoomTypeOption, Stay, StayAction, StayIntent,
    StayPage,
    build_stay_command, can_change_dates, can_upgrade,
};
use crate::screens::{
    StayRecord, change_dates_terms, rates_for_type, retryable, stay_type_id, upgrade_room_options,
    upgrade_terms,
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

fn stay(state: &str, arrival: &str, departure: &str) -> Stay {
    Stay {
        id: "stay1".to_owned(),
        state: state.to_owned(),
        guest_id: "g1".to_owned(),
        reservation_id: "res1".to_owned(),
        room_id: "room1".to_owned(),
        arrival: arrival.to_owned(),
        departure: departure.to_owned(),
        adults: 2,
        total_minor: 500_000,
        currency: "THB".to_owned(),
        permissions: vec!["pms.frontdesk".to_owned()],
    }
}

fn room(id: &str, number: &str, type_id: &str, cleanliness: &str, active: bool) -> Room {
    Room {
        id: id.to_owned(),
        number: number.to_owned(),
        type_id: type_id.to_owned(),
        building: String::new(),
        floor: String::new(),
        cleanliness: cleanliness.to_owned(),
        active,
        dnd: false,
    }
}

fn rate(id: &str, name: &str, type_id: &str, active: bool) -> RateOption {
    RateOption {
        id: id.to_owned(),
        name: name.to_owned(),
        type_id: type_id.to_owned(),
        active,
    }
}

#[test]
fn stay_date_gates_match_server() {
    assert!(can_change_dates("reserved"));
    assert!(can_change_dates("in_house"));
    assert!(!can_change_dates("checked_out"));
    assert!(!can_change_dates("cancelled"));
    assert!(!can_change_dates("completed"));
    assert!(!can_change_dates("no_show"));
    assert!(!can_change_dates(""));
    assert!(can_upgrade("in_house"));
    assert!(!can_upgrade("reserved"));
    assert!(!can_upgrade("checked_out"));
    assert!(!can_upgrade(""));
}

#[test]
fn change_dates_terms_hold() {
    let reserved = stay("reserved", "2026-06-12", "2026-06-15");
    let ok = change_dates_terms(
        &reserved,
        "2026-06-10",
        " 2026-06-12 ",
        "2026-06-18",
        "rate1",
        " Guest extended ",
    )
    .expect("reserved extension");
    assert_eq!(ok.0, "2026-06-12");
    assert_eq!(ok.1, "2026-06-18");
    assert_eq!(ok.2, "rate1");
    assert_eq!(ok.3, "Guest extended");

    let past = change_dates_terms(&reserved, "2026-06-13", "2026-06-12", "2026-06-18", "rate1", "r");
    assert!(past.as_ref().is_err_and(|message| message.contains("before the current business date")), "{past:?}");
    let flat = change_dates_terms(&reserved, "2026-06-10", "2026-06-12", "2026-06-12", "rate1", "r");
    assert!(flat.as_ref().is_err_and(|message| message.contains("after arrival")), "{flat:?}");
    let bad = change_dates_terms(&reserved, "2026-06-10", "12/06/2026", "2026-06-18", "rate1", "r");
    assert!(bad.as_ref().is_err_and(|message| message.contains("valid arrival")), "{bad:?}");
    let no_rate = change_dates_terms(&reserved, "2026-06-10", "2026-06-12", "2026-06-18", " ", "r");
    assert!(no_rate.as_ref().is_err_and(|message| message.contains("rate plan")), "{no_rate:?}");
    let no_reason = change_dates_terms(&reserved, "2026-06-10", "2026-06-12", "2026-06-18", "rate1", " ");
    assert!(no_reason.as_ref().is_err_and(|message| message.contains("reason")), "{no_reason:?}");
    let long = change_dates_terms(&reserved, "2026-06-10", "2026-06-12", "2026-06-18", "rate1", &"r".repeat(2001));
    assert!(long.as_ref().is_err_and(|message| message.contains("2000")), "{long:?}");
    let no_business = change_dates_terms(&reserved, " ", "2026-06-12", "2026-06-18", "rate1", "r");
    assert!(no_business.as_ref().is_err_and(|message| message.contains("business date is missing")), "{no_business:?}");

    let in_house = stay("in_house", "2026-06-08", "2026-06-12");
    let extended = change_dates_terms(&in_house, "2026-06-10", "2026-06-08", "2026-06-15", "rate1", "Extend");
    assert!(extended.is_ok(), "{extended:?}");
    let moved_arrival = change_dates_terms(&in_house, "2026-06-10", "2026-06-09", "2026-06-15", "rate1", "Extend");
    assert!(moved_arrival.as_ref().is_err_and(|message| message.contains("Arrival cannot change")), "{moved_arrival:?}");
    let today = change_dates_terms(&in_house, "2026-06-10", "2026-06-08", "2026-06-10", "rate1", "Extend");
    assert!(today.as_ref().is_err_and(|message| message.contains("check-out")), "{today:?}");

    let closed = stay("checked_out", "2026-06-08", "2026-06-12");
    let shut = change_dates_terms(&closed, "2026-06-10", "2026-06-08", "2026-06-15", "rate1", "Extend");
    assert!(shut.as_ref().is_err_and(|message| message.contains("closed")), "{shut:?}");
}

#[test]
fn upgrade_terms_hold() {
    let in_house = stay("in_house", "2026-06-08", "2026-06-12");
    let ok = upgrade_terms(&in_house, "2026-06-10", " room2 ", "rate3", " Anniversary ").expect("upgrade");
    assert_eq!(ok.0, "room2");
    assert_eq!(ok.1, "rate3");
    assert_eq!(ok.2, "Anniversary");

    let reserved = stay("reserved", "2026-06-12", "2026-06-15");
    let early = upgrade_terms(&reserved, "2026-06-10", "room2", "rate3", "r");
    assert!(early.as_ref().is_err_and(|message| message.contains("in-house")), "{early:?}");
    let due = upgrade_terms(&in_house, "2026-06-12", "room2", "rate3", "r");
    assert!(due.as_ref().is_err_and(|message| message.contains("check-out")), "{due:?}");
    let same = upgrade_terms(&in_house, "2026-06-10", "room1", "rate3", "r");
    assert!(same.as_ref().is_err_and(|message| message.contains("Move room")), "{same:?}");
    let no_room = upgrade_terms(&in_house, "2026-06-10", " ", "rate3", "r");
    assert!(no_room.as_ref().is_err_and(|message| message.contains("Choose a room")), "{no_room:?}");
    let no_rate = upgrade_terms(&in_house, "2026-06-10", "room2", "", "r");
    assert!(no_rate.as_ref().is_err_and(|message| message.contains("rate plan")), "{no_rate:?}");
    let no_reason = upgrade_terms(&in_house, "2026-06-10", "room2", "rate3", "");
    assert!(no_reason.as_ref().is_err_and(|message| message.contains("reason")), "{no_reason:?}");
}

#[test]
fn upgrade_and_rate_options_filter() {
    let current = stay("in_house", "2026-06-08", "2026-06-12");
    let rooms = vec![
        room("room1", "101", "rt1", "inspected", true),
        room("room2", "301", "rt2", "inspected", true),
        room("room3", "302", "rt2", "dirty", true),
        room("room4", "303", "rt2", "inspected", false),
        room("room5", "102", "rt1", "inspected", true),
    ];
    assert_eq!(stay_type_id(&rooms, &current).as_deref(), Some("rt1"));
    let stranded = Stay { room_id: "gone".to_owned(), ..stay("in_house", "2026-06-08", "2026-06-12") };
    assert!(stay_type_id(&rooms, &stranded).is_none());
    let options = upgrade_room_options(&rooms, &current);
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].id, "room2");

    let rates = vec![
        rate("rate1", "Flex", "rt1", true),
        rate("rate2", "Old", "rt1", false),
        rate("rate3", "Suite flex", "rt2", true),
    ];
    let own = rates_for_type(&rates, "rt1");
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].id, "rate1");
    assert_eq!(rates_for_type(&rates, "").len(), 2);
    assert!(rates_for_type(&rates, "rt9").is_empty());
}

fn stay_intent(action: StayAction) -> StayIntent {
    StayIntent {
        stay_id: "stay1".to_owned(),
        action,
        key: "key-12345678".to_owned(),
    }
}

fn change_dates() -> StayAction {
    StayAction::ChangeDates {
        arrival: "2026-06-08".to_owned(),
        departure: "2026-06-15".to_owned(),
        rate_id: "rate1".to_owned(),
        reason: "Stay longer".to_owned(),
    }
}

fn upgrade() -> StayAction {
    StayAction::Upgrade {
        room_id: "room2".to_owned(),
        rate_id: "rate3".to_owned(),
        reason: "Anniversary".to_owned(),
    }
}

#[test]
fn build_stay_date_commands_envelope_and_validation_hold() {
    let command = build_stay_command("prop1", 7, Some(4), &stay_intent(change_dates())).expect("change dates");
    assert_eq!(command["operation"], "stay.change_dates");
    assert_eq!(command["propertyId"], "prop1");
    assert_eq!(command["expectedVersion"], 7);
    assert_eq!(command["input"]["id"], "stay1");
    assert_eq!(command["input"]["arrival"], "2026-06-08");
    assert_eq!(command["input"]["departure"], "2026-06-15");
    assert_eq!(command["input"]["rateId"], "rate1");
    assert_eq!(command["input"]["reason"], "Stay longer");
    assert_eq!(command["input"]["expectedStayVersion"], 4);

    let command = build_stay_command("prop1", 7, Some(4), &stay_intent(upgrade())).expect("upgrade");
    assert_eq!(command["operation"], "stay.upgrade");
    assert_eq!(command["input"]["roomId"], "room2");
    assert_eq!(command["input"]["rateId"], "rate3");
    assert_eq!(command["input"]["reason"], "Anniversary");
    assert_eq!(command["input"]["expectedStayVersion"], 4);

    let rejects = |action: StayAction| {
        assert!(matches!(
            build_stay_command("prop1", 7, Some(4), &stay_intent(action)),
            Err(PmsError::Invalid(_))
        ));
    };
    let mut flat = change_dates();
    if let StayAction::ChangeDates { departure, .. } = &mut flat {
        *departure = "2026-06-08".to_owned();
    }
    rejects(flat);
    let mut span = change_dates();
    if let StayAction::ChangeDates { arrival, departure, .. } = &mut span {
        *arrival = "2026-01-01".to_owned();
        *departure = "2028-01-02".to_owned();
    }
    rejects(span);
    let mut bad = change_dates();
    if let StayAction::ChangeDates { arrival, .. } = &mut bad {
        *arrival = "08-06-2026".to_owned();
    }
    rejects(bad);
    let mut no_rate = change_dates();
    if let StayAction::ChangeDates { rate_id, .. } = &mut no_rate {
        rate_id.clear();
    }
    rejects(no_rate);
    let mut blank_reason = upgrade();
    if let StayAction::Upgrade { reason, .. } = &mut blank_reason {
        *reason = "  ".to_owned();
    }
    rejects(blank_reason);
    let mut blank_room = upgrade();
    if let StayAction::Upgrade { room_id, .. } = &mut blank_room {
        room_id.clear();
    }
    rejects(blank_room);

    let mut bad_key = stay_intent(change_dates());
    bad_key.key = "x".to_owned();
    assert!(matches!(
        build_stay_command("prop1", 7, Some(4), &bad_key),
        Err(PmsError::Invalid(_))
    ));
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct StayRec {
    log: Arc<Mutex<Calls>>,
    post_status: u16,
}

impl StayRec {
    fn new() -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            post_status: 200,
        }
    }

    fn denied() -> Self {
        Self {
            post_status: 403,
            ..Self::new()
        }
    }

    fn stale() -> Self {
        Self {
            post_status: 409,
            ..Self::new()
        }
    }

    fn calls(&self) -> Calls {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for StayRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        Ok(TransportResponse {
            status: 200,
            body: stay_detail_body(),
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
                body: r#"{"data":{"id":"stay1","propertyId":"prop1","version":5},"context":{}}"#
                    .to_owned(),
            });
        }
        Ok(TransportResponse {
            status: self.post_status,
            body: if self.post_status == 409 {
                r#"{"error":{"code":"PMS_STAY_VERSION_CONFLICT","message":"stay version changed; reload"}}"#
                    .to_owned()
            } else {
                r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#.to_owned()
            },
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

fn stay_detail_body() -> String {
    r#"{"data":{"snapshot":{"property":{"id":"prop1","version":7,"businessDate":"2026-06-10","state":"open","config":{"currency":"THB"}},"records":[{"id":"stay1","kind":"stay","version":4,"updatedAt":100,"data":{"state":"in_house","guestId":"g1","reservationId":"res1","roomId":"room1","arrival":"2026-06-08","departure":"2026-06-12","adults":2}}]},"permissions":["pms.frontdesk"],"userId":"u1"},"context":{}}"#.to_owned()
}

fn http(rec: StayRec) -> HttpPmsPort<StayRec> {
    let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
    HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec).with_context(ctx)
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_stay_change_dates_and_upgrade_post() {
    let rec = StayRec::new();
    let port = http(rec.clone());
    let data = run(port.stay_action(&stay_intent(change_dates()))).expect("change dates post");
    assert_eq!(data["id"], "stay1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=detail&id=stay1"), "{}", calls[0].1);
    assert!(calls[1].1.ends_with("/pms"), "{}", calls[1].1);
    assert!(calls[1].0.contains(r#""operation":"stay.change_dates""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":7"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""arrival":"2026-06-08""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""departure":"2026-06-15""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""rateId":"rate1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedStayVersion":4"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));

    let rec = StayRec::new();
    let port = http(rec.clone());
    run(port.stay_action(&stay_intent(upgrade()))).expect("upgrade post");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].0.contains(r#""operation":"stay.upgrade""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""roomId":"room2""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""rateId":"rate3""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));

    let rec = StayRec::denied();
    let port = http(rec);
    let err = run(port.stay_action(&stay_intent(change_dates()))).expect_err("must deny");
    assert_eq!(err, PmsError::Forbidden);
}

fn posts(calls: &Calls) -> Vec<&(String, String, Vec<(String, String)>)> {
    calls
        .iter()
        .filter(|call| call.0.starts_with("POST "))
        .collect()
}

#[test]
fn http_stay_rejections_post_once_and_stay_non_retryable() {
    let rec = StayRec::denied();
    let port = http(rec.clone());
    let err = run(port.stay_action(&stay_intent(change_dates()))).expect_err("denied role");
    assert_eq!(err, PmsError::Forbidden);
    assert!(!retryable(&err), "{err:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0].0, "GET");
    let sent = posts(&calls);
    assert_eq!(sent.len(), 1, "{calls:?}");
    assert!(sent[0].0.contains(r#""operation":"stay.change_dates""#), "{}", sent[0].0);
    assert!(sent[0].0.contains(r#""expectedStayVersion":4"#), "{}", sent[0].0);
    assert_eq!(header(&sent[0].2, "idempotency-key"), Some("key-12345678"));

    let rec = StayRec::stale();
    let port = http(rec.clone());
    let err = run(port.stay_action(&stay_intent(change_dates()))).expect_err("stale version");
    assert_eq!(
        err,
        PmsError::Conflict(
            "PMS_STAY_VERSION_CONFLICT: stay version changed; reload".to_owned()
        )
    );
    assert!(!retryable(&err), "{err:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0].0, "GET");
    let sent = posts(&calls);
    assert_eq!(sent.len(), 1, "{calls:?}");
    assert!(sent[0].0.contains(r#""operation":"stay.change_dates""#), "{}", sent[0].0);
    assert!(sent[0].0.contains(r#""expectedVersion":7"#), "{}", sent[0].0);
    assert!(sent[0].0.contains(r#""expectedStayVersion":4"#), "{}", sent[0].0);

    let rec = StayRec::stale();
    let port = http(rec.clone());
    let err = run(port.stay_action(&stay_intent(upgrade()))).expect_err("stale upgrade");
    assert!(matches!(err, PmsError::Conflict(_)), "{err:?}");
    assert!(!retryable(&err), "{err:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    let sent = posts(&calls);
    assert_eq!(sent.len(), 1, "{calls:?}");
    assert!(sent[0].0.contains(r#""operation":"stay.upgrade""#), "{}", sent[0].0);
    assert!(sent[0].0.contains(r#""expectedStayVersion":4"#), "{}", sent[0].0);
}

#[test]
fn http_context_user_stamp_reaches_stay_get_and_post_once() {
    let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
    let stale = vec![
        ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
        ("X-ErPx-CoNtExT-UsEr".to_owned(), "stale-user".to_owned()),
        ("x-ERPX-context-USER".to_owned(), "stale-user-2".to_owned()),
    ];
    fn sent<'a>(call: &'a (String, String, Vec<(String, String)>)) -> Vec<&'a str> {
        call.2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect::<Vec<&'a str>>()
    }
    let rec = StayRec::new();
    let port = HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale.clone(),
        rec.clone(),
    )
    .with_context(ctx.clone())
    .with_context_user("u-1");
    run(port.stay_action(&stay_intent(change_dates()))).expect("change dates post");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        assert_eq!(sent(call), vec!["u-1"]);
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co1"));
    }
    let long = "u".repeat(257);
    for replacement in [None, Some(""), Some("üser-1"), Some(long.as_str())] {
        let rec = StayRec::new();
        let mut port = HttpPmsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale.clone(),
            rec.clone(),
        )
        .with_context(ctx.clone());
        if let Some(user) = replacement {
            port = port.with_context_user(user);
        }
        run(port.stay_action(&stay_intent(change_dates()))).expect("change dates unstamped");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        for (index, call) in calls.iter().enumerate() {
            assert_eq!(
                header(&call.2, "x-erpx-context-user"),
                None,
                "replacement {replacement:?} call {index}"
            );
            assert!(
                sent(call).is_empty(),
                "replacement {replacement:?} call {index} sent {:?}",
                sent(call)
            );
        }
    }
}

struct StayRenderPort {
    stay: Stay,
    rooms: Vec<Room>,
    detail: Option<ReservationDetail>,
}

impl PmsPort for StayRenderPort {
    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>> {
        let found = self.rooms.iter().find(|room| room.id == id).cloned();
        Box::pin(async move { Ok(found) })
    }

    fn list_stays<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        let stay = self.stay.clone();
        Box::pin(async move {
            Ok(StayPage {
                items: vec![stay],
                next_cursor: None,
            })
        })
    }

    fn get_stay<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Stay>> {
        let stay = self.stay.clone();
        Box::pin(async move { Ok(Some(stay)) })
    }

    fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        let rooms = self.rooms.clone();
        Box::pin(async move {
            Ok(RoomPage {
                items: rooms,
                next_cursor: None,
            })
        })
    }

    fn list_guests<'a>(&'a self, _stay_id: &'a str) -> Fut<'a, Vec<GuestOption>> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn list_guest_accounts_in<'a>(
        &'a self,
        _filter: &'a AccountFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, GuestAccountPage> {
        let permissions = self.stay.permissions.clone();
        Box::pin(async move {
            Ok(GuestAccountPage {
                items: Vec::new(),
                next_cursor: None,
                permissions,
            })
        })
    }

    fn get_reservation<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<ReservationDetail>> {
        let detail = self.detail.clone();
        Box::pin(async move { Ok(detail) })
    }

    fn stay_action<'a>(&'a self, _intent: &'a StayIntent) -> Fut<'a, Value> {
        Box::pin(async move { Ok(Value::Null) })
    }
}

#[derive(Clone)]
struct RootProps {
    port: Arc<dyn PmsPort>,
}

fn root(props: RootProps) -> Element {
    StayRecord(props.port, "acme".to_owned(), "stay1".to_owned())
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

fn detail(has_policy: bool) -> ReservationDetail {
    ReservationDetail {
        reservation: Reservation {
            id: "res1".to_owned(),
            number: "R-1".to_owned(),
            guest_id: "g1".to_owned(),
            guest_name: "Ada".to_owned(),
            source: "direct".to_owned(),
            state: "confirmed".to_owned(),
            external_ref: String::new(),
            group_name: String::new(),
            campaign_code: String::new(),
            notes: String::new(),
            has_booking_policy: has_policy,
        },
        stays: Vec::new(),
        rooms: Vec::new(),
        permissions: vec!["pms.frontdesk".to_owned()],
        property_id: "prop1".to_owned(),
        property_version: 7,
        reservation_version: Some(2),
        business_date: "2026-06-10".to_owned(),
        room_types: vec![
            RoomTypeOption {
                id: "rt1".to_owned(),
                name: "Deluxe".to_owned(),
                capacity: 2,
            },
            RoomTypeOption {
                id: "rt2".to_owned(),
                name: "Suite".to_owned(),
                capacity: 4,
            },
        ],
        rates: vec![
            rate("rate1", "Flex", "rt1", true),
            rate("rate2", "Old", "rt1", false),
            rate("rate3", "Suite flex", "rt2", true),
        ],
    }
}

fn stay_text(stay: Stay, detail: ReservationDetail) -> String {
    let port: Arc<dyn PmsPort> = Arc::new(StayRenderPort {
        stay,
        rooms: vec![
            room("room1", "101", "rt1", "inspected", true),
            room("room2", "301", "rt2", "inspected", true),
        ],
        detail: Some(detail),
    });
    let dom = VirtualDom::new_with_props(root, RootProps { port });
    render_text(dom)
}

#[test]
fn rendered_stay_dates_and_upgrade_by_role() {
    let in_house = stay_text(stay("in_house", "2026-06-08", "2026-06-12"), detail(false));
    assert!(in_house.contains("Change dates"), "{in_house}");
    assert!(in_house.contains("Upgrade room"), "{in_house}");
    assert!(in_house.contains("Extending the departure"), "{in_house}");
    assert!(in_house.contains("Upgrading moves this in-house stay"), "{in_house}");
    assert!(in_house.contains("Flex"), "{in_house}");
    assert!(in_house.contains("301"), "{in_house}");
    assert!(in_house.contains("Suite flex"), "{in_house}");
    assert!(!in_house.contains("online booking policy"), "{in_house}");

    let reserved = stay_text(stay("reserved", "2026-06-12", "2026-06-15"), detail(true));
    assert!(reserved.contains("online booking policy"), "{reserved}");
    assert!(!reserved.contains("Change dates"), "{reserved}");
    assert!(!reserved.contains("Upgrade room"), "{reserved}");

    let mut denied_stay = stay("in_house", "2026-06-08", "2026-06-12");
    denied_stay.permissions = Vec::new();
    let denied = stay_text(denied_stay, detail(false));
    assert!(!denied.contains("Change dates"), "{denied}");
    assert!(!denied.contains("Upgrade room"), "{denied}");
    assert!(
        denied.contains("Front-desk actions need the front desk permission"),
        "{denied}"
    );

    let closed = stay_text(stay("checked_out", "2026-06-08", "2026-06-12"), detail(false));
    assert!(!closed.contains("Change dates"), "{closed}");
    assert!(!closed.contains("Upgrade room"), "{closed}");
    assert!(
        closed.contains("No front-desk actions are available"),
        "{closed}"
    );
}

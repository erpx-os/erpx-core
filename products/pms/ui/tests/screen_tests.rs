use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_pms_product_ui::port::{
    AccountFilter, CashierPage, Folio, Fut, Guest, GuestAccount, GuestAccountDetail,
    GuestAccountPage, GuestFilter, GuestOption, GuestPage, HousekeepingPage, HttpPmsPort,
    MaintenanceBlock, Night, NightAuditPage, PmsError, PmsPort, RateOption, Reservation,
    ReservationDetail, ReservationFilter, ReservationGuestInput, ReservationLineInput,
    ReservationPage, Room, RoomFilter, RoomPage, RoomTypeOption, SectionAction, SectionIntent,
    ServiceRequest, Shift, StaffOption, Stay, StayAction, StayFilter, StayIntent, StayPage, Task,
    TodayView, build_section_command, build_stay_command, can_approve, can_assign_room,
    can_charge_add, can_edit_request, can_guest_save, can_guests_view, can_housekeeping,
    can_inspect, can_maintenance, can_maintenance_close, can_night_resume, can_reservation_cancel,
    can_reservation_no_show, can_reservations, can_service_request, can_shift_close,
    can_shift_review, can_task_assign, can_task_complete, can_task_inspect, can_task_start,
    can_audit, can_cancel, can_cashier, can_change_guest, can_check_in, can_checkout,
    can_financial, can_frontdesk, can_move_room, can_no_show, can_route_guest_account, page_no,
    parse_minor, parse_signed_minor, prev_cursor,
};
use erpx_pms_product_ui::screens::{
    Pick, account_due_line, active_maintenance, can_open_shift, can_start_night, error_line,
    filter_tasks, find_guest, find_room, find_shift, find_stay, folio_due_line, guest_rows,
    linked_stays, money, next_intent, next_section_intent, open_requests, own_open_shift,
    pick_account, pick_guest, pick_night, pick_reservation, pick_room, pick_shift, pick_stay,
    pick_task, rates_for_type, request_state_label, reservation_rows, retryable, room_label,
    room_rows, route_account_label, route_account_options, section_terms_changed, shift_rows,
    shift_state_label, staff_label, stay_rows, task_kind_label, task_rows, task_state_label,
    terms_changed, today_counts, today_stays,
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

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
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

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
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
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("post is not used by reads".to_owned())
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by reads".to_owned())
    }
}

struct Mock {
    rooms: Vec<Room>,
    stays: Vec<Stay>,
    tasks: Vec<Task>,
    blocks: Vec<MaintenanceBlock>,
    staff: Vec<StaffOption>,
    nights: Vec<Night>,
    accounts: Vec<GuestAccount>,
    reservations: Vec<Reservation>,
    guests: Vec<GuestOption>,
    directory: Vec<Guest>,
    shifts: Vec<Shift>,
    fail: Option<PmsError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            rooms: vec![
                Room {
                    id: "r1".to_owned(),
                    number: "101".to_owned(),
                    type_id: "deluxe".to_owned(),
                    building: "A".to_owned(),
                    floor: "1".to_owned(),
                    cleanliness: "clean".to_owned(),
                    active: true,
                },
                Room {
                    id: "r2".to_owned(),
                    number: "102".to_owned(),
                    type_id: "deluxe".to_owned(),
                    building: "A".to_owned(),
                    floor: "1".to_owned(),
                    cleanliness: "inspected".to_owned(),
                    active: true,
                },
            ],
            stays: vec![Stay {
                id: "s1".to_owned(),
                state: "in_house".to_owned(),
                guest_id: "g1".to_owned(),
                reservation_id: "res1".to_owned(),
                room_id: "r1".to_owned(),
                arrival: "2026-01-01".to_owned(),
                departure: "2026-01-03".to_owned(),
                adults: 2,
                total_minor: 397_800,
                currency: "THB".to_owned(),
                permissions: vec!["pms.frontdesk".to_owned()],
            }],
            tasks: vec![Task {
                id: "t1".to_owned(),
                room_id: "r1".to_owned(),
                kind: "departure".to_owned(),
                date: "2026-01-01".to_owned(),
                state: "pending".to_owned(),
                priority: "urgent".to_owned(),
                assignee_id: "u2".to_owned(),
                checklist: vec!["Bathroom".to_owned()],
                checked: Vec::new(),
                notes: String::new(),
                completed_by: String::new(),
            }],
            blocks: vec![MaintenanceBlock {
                id: "b1".to_owned(),
                name: "Repair".to_owned(),
                room_id: "r2".to_owned(),
                from: "2026-01-01".to_owned(),
                to: "2026-01-02".to_owned(),
                kind: "maintenance".to_owned(),
                state: "active".to_owned(),
            }],
            staff: vec![StaffOption {
                id: "u2".to_owned(),
                name: "Bea".to_owned(),
            }],
            nights: vec![Night {
                id: "n1".to_owned(),
                date: "2025-12-31".to_owned(),
                state: "completed".to_owned(),
                message: String::new(),
            }],
            accounts: vec![GuestAccount {
                id: "ga1".to_owned(),
                name: "Ada bill".to_owned(),
                guest_id: "g1".to_owned(),
                reservation_id: "res1".to_owned(),
                state: "open".to_owned(),
                due_minor: Some(1_500),
                advance_minor: Some(0),
                deposit_minor: Some(0),
                currency: "THB".to_owned(),
            }],
            reservations: vec![Reservation {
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
                has_booking_policy: false,
            }],
            guests: vec![GuestOption {
                id: "g1".to_owned(),
                name: "Ada".to_owned(),
            }],
            directory: vec![Guest {
                id: "g1".to_owned(),
                name: "Ada".to_owned(),
                email: "ada@example.com".to_owned(),
                phone: "+66812345678".to_owned(),
                nationality: "Thai".to_owned(),
                document_ref: "Passport-1".to_owned(),
                notes: "Quiet room".to_owned(),
                preferred_language: "en".to_owned(),
                room_preference: "High floor".to_owned(),
                requests: vec![
                    ServiceRequest {
                        id: "sr1".to_owned(),
                        text: "Extra towels".to_owned(),
                        state: "open".to_owned(),
                    },
                    ServiceRequest {
                        id: "sr2".to_owned(),
                        text: "Late checkout".to_owned(),
                        state: "completed".to_owned(),
                    },
                ],
            }],
            shifts: vec![Shift {
                id: "sh1".to_owned(),
                name: "Morning shift".to_owned(),
                user_id: "u1".to_owned(),
                date: "2026-01-01".to_owned(),
                state: "open".to_owned(),
                opening_minor: 10_000,
                cash_minor: 12_500,
                counted_minor: 0,
                variance_minor: 0,
                handover: String::new(),
                reviewed_by: String::new(),
            }],
            fail: None,
        }
    }
}

impl PmsPort for Mock {
    fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        let page = RoomPage {
            items: self.rooms.clone(),
            next_cursor: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>> {
        let found = self.rooms.iter().find(|room| room.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_stays<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        let page = StayPage {
            items: self.stays.clone(),
            next_cursor: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_stay<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Stay>> {
        let found = self.stays.iter().find(|stay| stay.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_tasks_in<'a>(
        &'a self,
        _filter: &'a RoomFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, HousekeepingPage> {
        let page = HousekeepingPage {
            items: self.tasks.clone(),
            next_cursor: None,
            rooms: self.rooms.clone(),
            blocks: self.blocks.clone(),
            staff: self.staff.clone(),
            permissions: vec!["pms.housekeeping".to_owned(), "pms.inspect".to_owned()],
            user_id: "u1".to_owned(),
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_task<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Task>> {
        let found = self.tasks.iter().find(|task| task.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_night_audits<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, NightAuditPage> {
        let page = NightAuditPage {
            items: self.nights.clone(),
            next_cursor: None,
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
            currency: "THB".to_owned(),
            permissions: vec!["pms.audit".to_owned()],
            day_controls: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_night<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Night>> {
        let found = self.nights.iter().find(|night| night.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn today<'a>(&'a self) -> Fut<'a, TodayView> {
        let view = TodayView {
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
            currency: "THB".to_owned(),
            permissions: vec!["pms.cashier".to_owned()],
            rooms: self.rooms.clone(),
            stays: self.stays.clone(),
            tasks: self.tasks.clone(),
            accounts: self.accounts.clone(),
            guests: self.guests.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(view),
            }
        })
    }

    fn list_reservations_in<'a>(
        &'a self,
        _filter: &'a ReservationFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, ReservationPage> {
        let page = ReservationPage {
            items: self.reservations.clone(),
            next_cursor: None,
            stays: self.stays.clone(),
            guests: self.guests.clone(),
            room_types: vec![RoomTypeOption {
                id: "deluxe".to_owned(),
                name: "Deluxe".to_owned(),
                capacity: 2,
            }],
            rates: vec![RateOption {
                id: "rate1".to_owned(),
                name: "Standard nightly".to_owned(),
                type_id: "deluxe".to_owned(),
                active: true,
            }],
            permissions: vec!["pms.reservations".to_owned()],
            business_date: "2026-01-01".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_reservation<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ReservationDetail>> {
        let found = self
            .reservations
            .iter()
            .find(|item| item.id == id)
            .map(|reservation| ReservationDetail {
                reservation: reservation.clone(),
                stays: self
                    .stays
                    .iter()
                    .filter(|stay| stay.reservation_id == id)
                    .cloned()
                    .collect(),
                rooms: self.rooms.clone(),
                permissions: vec!["pms.reservations".to_owned()],
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_guest_accounts_in<'a>(
        &'a self,
        _filter: &'a AccountFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, GuestAccountPage> {
        let page = GuestAccountPage {
            items: self.accounts.clone(),
            next_cursor: None,
            permissions: vec!["pms.cashier".to_owned()],
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_guest_account<'a>(&'a self, id: &'a str) -> Fut<'a, Option<GuestAccountDetail>> {
        let found = self
            .accounts
            .iter()
            .find(|account| account.id == id)
            .map(|account| GuestAccountDetail {
                account: account.clone(),
                entries: Vec::new(),
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_guests_in<'a>(
        &'a self,
        _filter: &'a GuestFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, GuestPage> {
        let page = GuestPage {
            items: self.directory.clone(),
            next_cursor: None,
            permissions: vec![
                "pms.reservations".to_owned(),
                "pms.frontdesk".to_owned(),
            ],
            property_state: "open".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_guest<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Guest>> {
        let found = self.directory.iter().find(|guest| guest.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_cashier<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CashierPage> {
        let page = CashierPage {
            items: self.shifts.clone(),
            next_cursor: None,
            permissions: vec!["pms.cashier".to_owned()],
            user_id: "u1".to_owned(),
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
            currency: "THB".to_owned(),
            staff: self.staff.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_shift<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Shift>> {
        let found = self.shifts.iter().find(|shift| shift.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }
}

#[test]
fn mock_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_rooms(None)).expect("room page");
    let rows = room_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "101");
    assert_eq!(rows[0].sub, "A · 1 · clean");
    assert_eq!(rows[0].amount, "");
    assert_eq!(pick_room(&page, "r2"), Pick::Show("r2".to_owned()));
    assert_eq!(pick_room(&page, "gone"), Pick::Missing("gone".to_owned()));
    let found = run(mock.get_room("r2")).expect("room read");
    assert_eq!(found.map(|room| room.number), Some("102".to_owned()));
    let absent = run(mock.get_room("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert!(find_room(&page, "r1").is_some());
}

#[test]
fn mock_stay_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_stays(None)).expect("stay page");
    let rows = stay_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "2026-01-01 · 2026-01-03");
    assert_eq!(rows[0].sub, "in_house · r1");
    assert_eq!(rows[0].amount, "3,978.00 THB");
    assert_eq!(pick_stay(&page, "s1"), Pick::Show("s1".to_owned()));
    assert_eq!(pick_stay(&page, "nope"), Pick::Missing("nope".to_owned()));
    assert!(find_stay(&page, "s1").is_some());
    let found = run(mock.get_stay("s1")).expect("stay read");
    assert_eq!(found.map(|stay| stay.state), Some("in_house".to_owned()));
}

#[test]
fn empty_pages_have_no_rows() {
    let rooms = RoomPage {
        items: Vec::new(),
        next_cursor: None,
    };
    let stays = StayPage {
        items: Vec::new(),
        next_cursor: None,
    };
    assert!(room_rows(&rooms).is_empty());
    assert!(stay_rows(&stays).is_empty());
    assert_eq!(pick_room(&rooms, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(pick_stay(&stays, "x"), Pick::Missing("x".to_owned()));
}

#[test]
fn money_formats_minor_units() {
    assert_eq!(money(186_400, "THB"), "1,864.00 THB");
    assert_eq!(money(0, "THB"), "0.00 THB");
    assert_eq!(money(5, ""), "0.05");
    assert_eq!(money(-500, "USD"), "-5.00 USD");
    assert_eq!(money(1_234_567_890, "THB"), "12,345,678.90 THB");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&PmsError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&PmsError::Unauthorized));
    assert_eq!(
        error_line(&PmsError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&PmsError::NotFound));
    assert_eq!(
        error_line(&PmsError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&PmsError::Unavailable("down".to_owned())));
    assert!(!retryable(&PmsError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(PmsError::Unavailable("down".to_owned()));
    let err = run(mock.list_rooms(None)).expect_err("page must fail");
    assert_eq!(err, PmsError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpPmsPort<Rec> {
    HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        transport,
    )
    .with_context(ctx())
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;
type Reply = Result<(u16, String), String>;
type Gets = Vec<(String, Reply)>;

#[derive(Clone)]
struct RouteRec {
    log: Arc<Mutex<Calls>>,
    gets: Gets,
    post_reply: Reply,
}

impl RouteRec {
    fn new(gets: Gets, post_reply: Reply) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            gets,
            post_reply,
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
        for (needle, reply) in &self.gets {
            if url.contains(needle.as_str()) {
                return match reply {
                    Ok((status, body)) => Ok(TransportResponse {
                        status: *status,
                        body: body.clone(),
                    }),
                    Err(message) => Err(message.clone()),
                };
            }
        }
        Err(format!("no route for {url}"))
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
        match &self.post_reply {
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
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        match &self.post_reply {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }
}

fn route_http(transport: RouteRec) -> HttpPmsPort<RouteRec> {
    HttpPmsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

fn ok(status: u16, body: &str) -> Reply {
    Ok((status, body.to_owned()))
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_rooms_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"properties":[],"snapshot":null,"defaultDate":"2026-01-01","readiness":[],"permissions":[],"userId":"u1"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_rooms(Some("2"))).expect("page");
    assert!(page.items.is_empty());
    assert_eq!(page.next_cursor, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/rooms?page=2"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn http_list_rooms_parse_page() {
    let rec = Rec::new(
        200,
        r##"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"r2","kind":"room","version":1,"updatedAt":100,"data":{"number":"102","typeId":"deluxe","building":"B","floor":"1","active":true,"cleanliness":"inspected","dnd":false}},{"id":"t1","kind":"room_type","version":1,"updatedAt":100,"data":{"name":"Deluxe","capacity":2,"amenities":""}},{"id":"r1","kind":"room","version":1,"updatedAt":100,"data":{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean","dnd":false}}],"listMeta":{"section":"rooms","kind":"room","ids":["r1","r2"],"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":true}},"defaultDate":"2026-01-01"},"context":{}}"##,
    );
    let port = http(rec.clone());
    let page = run(port.list_rooms(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("1"));
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "r1");
    assert_eq!(page.items[0].number, "101");
    assert_eq!(page.items[0].type_id, "deluxe");
    assert_eq!(page.items[0].building, "A");
    assert_eq!(page.items[0].floor, "1");
    assert_eq!(page.items[0].cleanliness, "clean");
    assert!(page.items[0].active);
    assert_eq!(page.items[1].number, "102");
    assert_eq!(page.items[1].cleanliness, "inspected");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/rooms"
    );
}

#[test]
fn http_list_stays_parse_page() {
    let rec = Rec::new(
        200,
        r##"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"g1","kind":"guest","version":1,"updatedAt":100,"data":{"name":"Ada","email":"","phone":""}},{"id":"s1","kind":"stay","version":2,"updatedAt":200,"data":{"reservationId":"res1","guestId":"g1","typeId":"deluxe","rateId":"rate1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","guestAccountId":"ga1","prices":[{"date":"2026-01-01","net":170000,"service":17000,"tax":11900,"total":198900},{"date":"2026-01-02","net":170000,"service":17000,"tax":11900,"total":198900}],"segments":[{"roomId":"r1","from":"2026-01-01","to":"2026-01-03"}]}}],"listMeta":{"section":"front-desk","kind":"stay","ids":["s1"],"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":false}},"defaultDate":"2026-01-01"},"context":{}}"##,
    );
    let port = http(rec.clone());
    let page = run(port.list_stays(None)).expect("page");
    assert_eq!(page.next_cursor, None);
    assert_eq!(page.items.len(), 1);
    let stay = &page.items[0];
    assert_eq!(stay.id, "s1");
    assert_eq!(stay.state, "in_house");
    assert_eq!(stay.guest_id, "g1");
    assert_eq!(stay.room_id, "r1");
    assert_eq!(stay.arrival, "2026-01-01");
    assert_eq!(stay.departure, "2026-01-03");
    assert_eq!(stay.adults, 2);
    assert_eq!(stay.total_minor, 397_800);
    assert_eq!(stay.currency, "THB");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/front-desk"
    );
}

#[test]
fn http_get_room_parse_detail() {
    let rec = Rec::new(
        200,
        r##"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"r1","kind":"room","version":1,"updatedAt":100,"data":{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean","dnd":false}}]},"defaultDate":"2026-01-01","permissions":[],"userId":"u1"},"context":{}}"##,
    );
    let port = http(rec.clone());
    let got = run(port.get_room("r1")).expect("room");
    let room = got.expect("some room");
    assert_eq!(room.number, "101");
    assert_eq!(room.cleanliness, "clean");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=r1"
    );
    let rec = Rec::new(
        200,
        &detail_body(&format!("[{}]", room_row("r/1", room_data())), "[]"),
    );
    let port = http(rec.clone());
    let got = run(port.get_room("r/1")).expect("room");
    assert_eq!(got.map(|room| room.id), Some("r/1".to_owned()));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=r%2F1"
    );
}

#[test]
fn http_get_stay_parse_detail() {
    let body = detail_body(
        &format!(
            "[{}]",
            stay_row(
                "s1",
                r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","guestAccountId":"ga1","prices":[{"date":"2026-01-01","net":170000,"service":17000,"tax":11900,"total":198900}]}"#
            )
        ),
        "[]",
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let got = run(port.get_stay("s1")).expect("stay");
    let stay = got.expect("some stay");
    assert_eq!(stay.total_minor, 198_900);
    assert_eq!(stay.currency, "THB");
    assert_eq!(stay.guest_id, "g1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_rooms(None)).expect_err("must be unauthorized");
    assert_eq!(err, PmsError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.get_stay("s1")).expect_err("must be unauthorized");
    assert_eq!(err, PmsError::Unauthorized);
}

#[test]
fn http_not_found_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_NOT_FOUND","message":"Hotel not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.get_room("r9")).expect_err("read must fail"),
        PmsError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_NOT_FOUND","message":"Hotel not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.get_stay("s9")).expect_err("read must fail"),
        PmsError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_room("r9")).expect_err("read must fail"),
        PmsError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"Hotel item not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.list_stays(None)).expect_err("list read must fail"),
        PmsError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_stays(None)).expect_err("list 404 must fail");
    assert_eq!(err, PmsError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_stays(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        PmsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PMS_BOARD_READ_INVALID","message":"The hotel room board could not be read."}}"#,
    ));
    let err = run(port.list_rooms(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        PmsError::Unavailable("The hotel room board could not be read.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpPmsPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_rooms(None)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        PmsError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_room("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        PmsError::Invalid("room id is required".to_owned())
    );
    let err = run(port.get_stay("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        PmsError::Invalid("stay id is required".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_folio("")).expect_err("empty folio id must fail");
    assert_eq!(
        err,
        PmsError::Invalid("stay id is required".to_owned())
    );
    let err = run(port.list_guests("")).expect_err("empty guest stay must fail");
    assert_eq!(
        err,
        PmsError::Invalid("stay id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.list_stays(Some("nope"))).expect_err("bad cursor must fail");
    assert_eq!(
        err,
        PmsError::Invalid("invalid page cursor".to_owned())
    );
    assert!(rec.calls().is_empty());
}

fn board(records: &str, meta: &str) -> String {
    format!(
        r##"{{"data":{{"properties":[],"snapshot":{{"property":{{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{{"currency":"THB"}}}} ,"records":{records},"listMeta":{meta}}},"defaultDate":"2026-01-01"}},"context":{{}}}}"##
    )
}

fn room_row(id: &str, data: &str) -> String {
    format!(r##"{{"id":"{id}","kind":"room","version":1,"updatedAt":100,"data":{data}}}"##)
}

fn room_data() -> &'static str {
    r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean","dnd":false}"#
}

fn stay_row(id: &str, data: &str) -> String {
    format!(r##"{{"id":"{id}","kind":"stay","version":2,"updatedAt":100,"data":{data}}}"##)
}

fn stay_data() -> &'static str {
    r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[{"date":"2026-01-01","net":100,"service":10,"tax":7,"total":117}]}"#
}

fn meta(ids: &str, has_next: bool) -> String {
    format!(
        r##"{{"section":"rooms","kind":"room","ids":{ids},"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":{has_next}}}"##
    )
}

fn detail_body(records: &str, permissions: &str) -> String {
    format!(
        r##"{{"data":{{"properties":[],"snapshot":{{"property":{{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{{"currency":"THB"}}}} ,"records":{records}}},"defaultDate":"2026-01-01","permissions":{permissions},"userId":"u1"}},"context":{{}}}}"##
    )
}

fn account_row(id: &str, data: &str) -> String {
    format!(r##"{{"id":"{id}","kind":"guest_account","version":1,"updatedAt":100,"data":{data}}}"##)
}

fn guest_row(id: &str, name: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"guest","version":1,"updatedAt":100,"data":{{"name":"{name}"}}}}"##
    )
}

fn unavailable<T: std::fmt::Debug>(result: Result<T, PmsError>) -> PmsError {
    result.expect_err("must be unavailable")
}

#[test]
fn http_list_rooms_malformed_payloads_fail() {
    let bodies = [
        r#"{"data":{"properties":[],"defaultDate":"2026-01-01"},"context":{}}"#.to_owned(),
        board(&room_row("r1", room_data()), "null"),
        format!(
            r##"{{"data":{{"snapshot":{{"property":{{"id":"p1","config":{{"currency":"THB"}}}} ,"listMeta":{}}}}}}},"context":{{}}}}"##,
            meta(r#"["r1"]"#, false)
        ),
        board("{}", &meta(r#"["r1"]"#, false)),
        board(
            &format!("[{}]", room_row("r1", room_data())),
            r#"{"section":"rooms","kind":"room","from":"2025-12-02","to":"2026-03-02","page":0,"hasNext":false}"#,
        ),
        board(
            &format!("[{}]", room_row("r1", room_data())),
            r#"{"section":"rooms","kind":"room","ids":[7],"page":0,"hasNext":false}"#,
        ),
        board(
            &format!("[{}]", room_row("r1", room_data())),
            r#"{"section":"rooms","kind":"room","ids":["r1"],"page":0}"#,
        ),
        board(
            &format!("[{}]", room_row("r1", room_data())),
            r#"{"section":"rooms","kind":"room","ids":["r1"],"hasNext":false}"#,
        ),
        board("[7]", &meta(r#"["r1"]"#, false)),
        board(
            &format!("[{}]", room_row("r1", room_data())),
            &meta(r#"["r9"]"#, false),
        ),
    ];
    for body in &bodies {
        let port = http(Rec::new(200, body));
        let err = unavailable(run(port.list_rooms(None)));
        assert!(
            matches!(err, PmsError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_list_rooms_malformed_rows_fail() {
    let datas = [
        r#"{"typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean"}"#,
        r#"{"number":"","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean"}"#,
        r#"{"number":"101","building":"A","floor":"1","active":true,"cleanliness":"clean"}"#,
        r#"{"number":"101","typeId":"deluxe","floor":"1","active":true,"cleanliness":"clean"}"#,
        r#"{"number":"101","typeId":"deluxe","building":"A","active":true,"cleanliness":"clean"}"#,
        r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","cleanliness":"clean"}"#,
        r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":"yes","cleanliness":"clean"}"#,
        r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true}"#,
        r#"{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":3}"#,
        r#"{"number":101,"typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean"}"#,
    ];
    for data in datas {
        let body = board(
            &format!("[{}]", room_row("r1", data)),
            &meta(r#"["r1"]"#, false),
        );
        let port = http(Rec::new(200, &body));
        let err = unavailable(run(port.list_rooms(None)));
        assert!(matches!(err, PmsError::Unavailable(_)), "data {data} gave {err:?}");
    }
    let body = board(
        r#"[{"kind":"room","version":1,"updatedAt":100,"data":{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean"}}]"#,
        &meta(r#"["r1"]"#, false),
    );
    let port = http(Rec::new(200, &body));
    assert!(matches!(
        unavailable(run(port.list_rooms(None))),
        PmsError::Unavailable(_)
    ));
}

#[test]
fn http_list_rooms_empty_ids_page_is_empty() {
    let body = board(
        &format!("[{}]", room_row("r1", room_data())),
        &meta("[]", false),
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_rooms(None)).expect("page");
    assert!(page.items.is_empty());
    assert_eq!(page.next_cursor, None);
    let body = board(
        &format!("[{}]", room_row("r1", room_data())),
        &meta("[]", true),
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_rooms(None)).expect("page");
    assert!(page.items.is_empty());
    assert_eq!(page.next_cursor.as_deref(), Some("1"));
}

#[test]
fn http_detail_absent_kind_and_shape_rules() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"Hotel item not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_room("r9")).expect("read"), None);
    assert_eq!(run(port.get_stay("s9")).expect("read"), None);
    assert_eq!(run(port.get_folio("s9")).expect("read"), None);
    let body = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_room("s1")).expect("read"), None);
    let body = detail_body(&format!("[{}]", room_row("r1", room_data())), "[]");
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_stay("r1")).expect("read"), None);
    assert_eq!(run(port.get_folio("r1")).expect("read"), None);
    assert!(run(port.list_guests("r1")).expect("read").is_empty());
    let port = http(Rec::new(200, &body));
    assert!(matches!(
        unavailable(run(port.get_room("r9"))),
        PmsError::Unavailable(_)
    ));
    let port = http(Rec::new(
        200,
        r#"{"data":{"properties":[],"snapshot":null,"defaultDate":"2026-01-01"},"context":{}}"#,
    ));
    assert_eq!(run(port.get_room("r9")).expect("read"), None);
    assert_eq!(run(port.get_stay("s9")).expect("read"), None);
    assert_eq!(run(port.get_folio("s9")).expect("read"), None);
    assert!(run(port.list_guests("s9")).expect("read").is_empty());
    let bad = detail_body(
        &format!(
            "[{}]",
            room_row(
                "r1",
                r#"{"typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean"}"#
            )
        ),
        "[]",
    );
    let port = http(Rec::new(200, &bad));
    assert!(matches!(
        unavailable(run(port.get_room("r1"))),
        PmsError::Unavailable(_)
    ));
}

#[test]
fn http_list_stays_malformed_rows_fail() {
    let datas = [
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","state":"in_house","prices":[]}"#,
        r#"{"roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[]}"#,
        r#"{"guestId":"g1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[]}"#,
        r#"{"guestId":"g1","roomId":"r1","departure":"2026-01-03","adults":2,"state":"in_house","prices":[]}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"prices":[]}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house"}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":{}}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[{"net":100,"service":10}]}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[{"total":"117"}]}"#,
        r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":"2","state":"in_house","prices":[]}"#,
    ];
    for data in datas {
        let body = board(
            &format!("[{}]", stay_row("s1", data)),
            &meta(r#"["s1"]"#, false),
        );
        let port = http(Rec::new(200, &body));
        let err = unavailable(run(port.list_stays(None)));
        assert!(matches!(err, PmsError::Unavailable(_)), "data {data} gave {err:?}");
    }
    let no_currency = format!(
        r##"{{"data":{{"snapshot":{{"property":{{"id":"prop1","config":{{"chartId":"c1"}}}} ,"records":[{}],"listMeta":{}}}}},"context":{{}}}}"##,
        stay_row("s1", stay_data()),
        meta(r#"["s1"]"#, false)
    );
    let port = http(Rec::new(200, &no_currency));
    assert!(matches!(
        unavailable(run(port.list_stays(None))),
        PmsError::Unavailable(_)
    ));
    let port = http(Rec::new(200, &no_currency));
    assert!(matches!(
        unavailable(run(port.get_stay("s1"))),
        PmsError::Unavailable(_)
    ));
}

#[test]
fn http_list_stays_price_derivation_and_redaction() {
    let derived = r#"{"guestId":"g1","roomId":"","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"status":"reserved","prices":[{"net":100,"service":10,"tax":7},{"net":200,"service":20,"tax":14,"total":234}]}"#;
    let body = board(
        &format!("[{}]", stay_row("s1", derived)),
        &meta(r#"["s1"]"#, false),
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_stays(None)).expect("page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].total_minor, 117 + 234);
    assert_eq!(page.items[0].room_id, "");
    assert_eq!(page.items[0].state, "reserved");
    let redacted = r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","prices":[]}"#;
    let body = board(
        &format!("[{}]", stay_row("s1", redacted)),
        &meta(r#"["s1"]"#, false),
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_stays(None)).expect("page");
    assert_eq!(page.items[0].total_minor, 0);
}

#[test]
fn http_get_stay_detail_found_and_missing() {
    let body = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let found = run(port.get_stay("s1")).expect("read").expect("stay");
    assert_eq!(found.total_minor, 117);
    assert_eq!(found.currency, "THB");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"Hotel item not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_stay("s9")).expect("read"), None);
}

#[test]
fn http_detail_denied_and_transport_fail() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_room("r1")).expect_err("must be unauthorized"),
        PmsError::Unauthorized
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        unavailable(run(port.get_stay("s1"))),
        PmsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PMS_FRONT_DESK_READ_INVALID","message":"The hotel front desk could not be read."}}"#,
    ));
    assert_eq!(
        unavailable(run(port.get_stay("s1"))),
        PmsError::Unavailable("The hotel front desk could not be read.".to_owned())
    );
}

#[test]
fn http_get_folio_detail_reads() {
    let records = format!(
        "[{},{}]",
        stay_row(
            "s1",
            r#"{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","guestAccountId":"ga1","prices":[]}"#
        ),
        account_row(
            "ga1",
            r#"{"state":"open","due":1500,"advance":500,"deposit":200}"#
        )
    );
    let rec = Rec::new(200, &detail_body(&records, r#"["pms.cashier"]"#));
    let port = http(rec.clone());
    let folio = run(port.get_folio("s1")).expect("folio").expect("some folio");
    assert_eq!(folio.account_id, "ga1");
    assert_eq!(folio.state, "open");
    assert_eq!(folio.due_minor, Some(1500));
    assert_eq!(folio.advance_minor, Some(500));
    assert_eq!(folio.deposit_minor, Some(200));
    assert_eq!(folio.currency, "THB");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    let port = http(Rec::new(200, &detail_body(&records, "[]")));
    let folio = run(port.get_folio("s1")).expect("folio").expect("some folio");
    assert_eq!(folio.account_id, "ga1");
    assert_eq!(folio.due_minor, None);
    assert_eq!(folio.advance_minor, None);
    assert_eq!(folio.deposit_minor, None);
    let linked = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let port = http(Rec::new(200, &linked));
    assert_eq!(run(port.get_folio("s1")).expect("folio"), None);
}

#[test]
fn http_list_guests_choices_reads() {
    let detail = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let choices = detail_body(
        &format!(
            "[{},{},{},{}]",
            guest_row("g2", "Bob"),
            guest_row("g1", "Ada"),
            guest_row("g2", "Bob"),
            guest_row("g3", "Cid")
        ),
        "[]",
    );
    let rec = RouteRec::new(
        vec![
            ("view=detail".to_owned(), ok(200, &detail)),
            ("view=choices".to_owned(), ok(200, &choices)),
        ],
        Err("post is not used by reads".to_owned()),
    );
    let port = route_http(rec.clone());
    let guests = run(port.list_guests("s1")).expect("guests");
    assert_eq!(
        guests,
        vec![
            GuestOption {
                id: "g1".to_owned(),
                name: "Ada".to_owned(),
            },
            GuestOption {
                id: "g2".to_owned(),
                name: "Bob".to_owned(),
            },
            GuestOption {
                id: "g3".to_owned(),
                name: "Cid".to_owned(),
            },
        ]
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=choices&kind=guest&selectedId=g1"
    );
    let rec = RouteRec::new(
        vec![(
            "view=detail".to_owned(),
            ok(
                404,
                r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"Hotel item not found in this workspace."}}"#,
            ),
        )],
        Err("post is not used by reads".to_owned()),
    );
    let port = route_http(rec.clone());
    assert!(run(port.list_guests("s9")).expect("guests").is_empty());
    assert_eq!(rec.calls().len(), 1);
    let rec = RouteRec::new(
        vec![
            ("view=detail".to_owned(), ok(200, &detail)),
            (
                "view=choices".to_owned(),
                ok(
                    403,
                    r#"{"error":{"code":"PMS_CHOICES_FORBIDDEN","message":"Guest and allocation choices require hotel operation permission."}}"#,
                ),
            ),
        ],
        Err("post is not used by reads".to_owned()),
    );
    let port = route_http(rec);
    assert_eq!(
        run(port.list_guests("s1")).expect_err("must be unauthorized"),
        PmsError::Unauthorized
    );
}

#[test]
fn http_stay_action_uses_detail_facts() {
    let detail = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = StayIntent {
        stay_id: "s1".to_owned(),
        action: StayAction::CheckIn,
        key: "key-12345678".to_owned(),
    };
    let data = run(port.stay_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    assert!(calls[1].0.starts_with("POST {"), "post call: {}", calls[1].0);
    assert!(calls[1].0.contains(r#""operation":"stay.check_in""#));
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert!(calls[1].0.contains(r#""expectedVersion":1"#));
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms"
    );
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::new(
        vec![(
            "view=detail".to_owned(),
            ok(
                404,
                r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"Hotel item not found in this workspace."}}"#,
            ),
        )],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    assert_eq!(
        run(port.stay_action(&intent)).expect_err("must be not found"),
        PmsError::NotFound
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn can_frontdesk_matches_server_stay_permission() {
    assert!(!can_frontdesk(&[]));
    assert!(!can_frontdesk(&[
        "pms.reservations".to_owned(),
        "pms.cashier".to_owned()
    ]));
    assert!(can_frontdesk(&[
        "pms.read".to_owned(),
        "pms.frontdesk".to_owned()
    ]));
    assert!(!can_frontdesk(&["PMS.FRONTDESK".to_owned()]));
}

#[test]
fn http_get_stay_carries_permissions() {
    let body = detail_body(
        &format!("[{}]", stay_row("s1", stay_data())),
        r#"["pms.read","pms.frontdesk"]"#,
    );
    let port = http(Rec::new(200, &body));
    let stay = run(port.get_stay("s1")).expect("stay").expect("some stay");
    assert_eq!(
        stay.permissions,
        vec!["pms.read".to_owned(), "pms.frontdesk".to_owned()]
    );
    assert!(can_frontdesk(&stay.permissions));
    let port = http(Rec::new(
        200,
        &detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]"),
    ));
    let stay = run(port.get_stay("s1")).expect("stay").expect("some stay");
    assert!(stay.permissions.is_empty());
    assert!(!can_frontdesk(&stay.permissions));
    let port = http(Rec::new(
        200,
        &detail_body(&format!("[{}]", stay_row("s1", stay_data())), "{}"),
    ));
    assert!(matches!(
        run(port.get_stay("s1")),
        Err(PmsError::Unavailable(_))
    ));
    let port = http(Rec::new(
        200,
        &detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[1]"),
    ));
    assert!(matches!(
        run(port.get_stay("s1")),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn http_list_stays_carries_permissions() {
    let body = r##"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"s1","kind":"stay","version":2,"updatedAt":200,"data":{"reservationId":"res1","guestId":"g1","typeId":"deluxe","rateId":"rate1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","guestAccountId":"ga1","prices":[{"date":"2026-01-01","net":170000,"service":17000,"tax":11900,"total":198900}]}}],"listMeta":{"section":"front-desk","kind":"stay","ids":["s1"],"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":false}},"permissions":["pms.frontdesk"],"defaultDate":"2026-01-01"},"context":{}}"##;
    let port = http(Rec::new(200, body));
    let page = run(port.list_stays(None)).expect("page");
    assert_eq!(page.items[0].permissions, vec!["pms.frontdesk".to_owned()]);
    let port = http(Rec::new(
        200,
        &board(
            &format!("[{}]", stay_row("s1", stay_data())),
            &meta(r#"["s1"]"#, false),
        ),
    ));
    let page = run(port.list_stays(None)).expect("page");
    assert!(page.items[0].permissions.is_empty());
}

#[test]
fn css_uses_horizon_pulse_tokens() {
    let css = include_str!("../src/pms.css");
    for token in [
        "--ui-font-sans",
        "--ui-ink-strong",
        "--ui-muted",
        "--ui-card",
        "--ui-line",
        "--ui-line-strong",
        "--ui-brand",
        "--ui-brand-strong",
        "--ui-brand-soft",
        "--ui-on-brand",
        "--ui-red",
        "--ui-green",
        "--ui-radius-lg",
        "--ui-radius-md",
        "--ui-control-height",
        "--ui-motion-fast",
        "--ui-ease-standard",
    ] {
        assert!(css.contains(token), "missing token {token}");
    }
    for hex in [
        "#17202b", "#62748a", "#d8e0ea", "#e6ecf2", "#b9cbdf", "#1d5fb8", "#b3261e",
        "#137333", "#eef4fc",
    ] {
        assert!(css.contains("var(--ui-"), "hex {hex} has no token context");
        assert!(!css.contains(&format!(":{hex}")), "bare hex {hex} after colon");
        assert!(!css.contains(&format!(" {hex}")), "bare hex {hex} after space");
    }
    assert!(!css.contains("cursor:pointer}\n.pms-tile"), "tile must not look clickable");
    assert!(!css.contains(".pms-tile{cursor"), "tile must not look clickable");
    assert!(
        css.contains(".pms-tile{text-align:left;background:var(--ui-card,#fff);border:1px solid var(--ui-line,#d8e0ea);border-radius:var(--ui-radius-lg,12px);padding:16px}"),
        "tile rule shape changed"
    );
}

#[test]
fn css_keyboard_focus_and_reduced_motion_hold() {
    let css = include_str!("../src/pms.css");
    assert!(css.contains(":focus-visible"));
    assert!(css.contains(".pms-input:focus-visible"));
    assert!(css.contains(".pms-row:focus-visible"));
    assert!(css.contains(".pms-btn:focus-visible"));
    assert!(css.contains("@media (prefers-reduced-motion:reduce)"));
    assert!(css.contains("transition:none"));
    assert!(css.contains("animation:none"));
}

#[test]
fn page_cursor_display_and_previous_step_by_server_page() {
    assert_eq!(page_no(None), 1);
    assert_eq!(page_no(Some("0")), 1);
    assert_eq!(page_no(Some("1")), 2);
    assert_eq!(page_no(Some("2")), 3);
    assert_eq!(page_no(Some("bad")), 1);
    assert_eq!(prev_cursor(None), None);
    assert_eq!(prev_cursor(Some("0")), None);
    assert_eq!(prev_cursor(Some("1")), None);
    assert_eq!(prev_cursor(Some("2")), Some("1".to_owned()));
    assert_eq!(prev_cursor(Some("7")), Some("6".to_owned()));
    assert_eq!(prev_cursor(Some("bad")), None);
}

#[test]
fn screens_source_has_no_mock_rows() {
    let src = include_str!("../src/screens.rs");
    let port = include_str!("../src/port.rs");
    for banned in ["Mock::", "sample()", "TODO", "FIXME"] {
        assert!(!src.contains(banned), "screens.rs contains {banned}");
        assert!(!port.contains(banned), "port.rs contains {banned}");
    }
}

fn intent(action: StayAction) -> StayIntent {
    StayIntent {
        stay_id: "s1".to_owned(),
        action,
        key: "key-12345678".to_owned(),
    }
}

#[test]
fn intent_key_reuse_rules_hold() {
    let prev = intent(StayAction::Cancel {
        reason: "guest asked".to_owned(),
    });
    let same = StayAction::Cancel {
        reason: "guest asked".to_owned(),
    };
    assert_eq!(
        next_intent(Some(prev.clone()), "s1", same.clone(), true),
        Some(prev.clone())
    );
    assert_eq!(
        next_intent(
            Some(prev.clone()),
            "s1",
            StayAction::Cancel {
                reason: "changed".to_owned()
            },
            true
        ),
        None
    );
    let fresh = next_intent(
        Some(prev.clone()),
        "s1",
        StayAction::Cancel {
            reason: "changed".to_owned(),
        },
        false,
    )
    .expect("certain change mints a new intent");
    assert_ne!(fresh.key, prev.key);
    assert_eq!(fresh.key.len(), 32);
    assert!(fresh.key.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let other = next_intent(Some(prev.clone()), "s2", same.clone(), true)
        .expect("a different stay always mints");
    assert_ne!(other.key, prev.key);
    assert!(terms_changed(
        Some(&prev),
        "s1",
        &StayAction::Cancel {
            reason: "changed".to_owned()
        },
        true
    ));
    assert!(!terms_changed(Some(&prev), "s1", &same, true));
    assert!(!terms_changed(
        Some(&prev),
        "s1",
        &StayAction::Cancel {
            reason: "changed".to_owned()
        },
        false
    ));
    assert!(!terms_changed(Some(&prev), "s1", &StayAction::CheckIn, true));
}

#[test]
fn stay_command_envelope_and_validation_hold() {
    let check_in = build_stay_command("prop1", 3, Some(2), &intent(StayAction::CheckIn))
        .expect("check-in envelope");
    assert_eq!(check_in["operation"], "stay.check_in");
    assert_eq!(check_in["propertyId"], "prop1");
    assert_eq!(check_in["expectedVersion"], 3);
    assert_eq!(check_in["input"]["id"], "s1");
    assert_eq!(check_in["input"].get("expectedStayVersion"), None);
    let checkout = build_stay_command(
        "prop1",
        3,
        Some(2),
        &intent(StayAction::CheckOut {
            late_fee_minor: 25_050,
            reason: " late ".to_owned(),
        }),
    )
    .expect("check-out envelope");
    assert_eq!(checkout["operation"], "stay.check_out");
    assert_eq!(checkout["input"]["lateFee"], 25_050);
    assert_eq!(checkout["input"]["reason"], "late");
    for action in [
        StayAction::CheckOut {
            late_fee_minor: -1,
            reason: String::new(),
        },
        StayAction::CheckOut {
            late_fee_minor: 100_000_000_000,
            reason: String::new(),
        },
        StayAction::Cancel {
            reason: "  ".to_owned(),
        },
        StayAction::NoShow {
            reason: String::new(),
        },
        StayAction::AssignRoom {
            room_id: String::new(),
            reason: String::new(),
        },
        StayAction::ChangeGuest {
            guest_id: String::new(),
        },
    ] {
        assert!(
            matches!(
                build_stay_command("prop1", 3, Some(2), &intent(action.clone())),
                Err(PmsError::Invalid(_))
            ),
            "action must be invalid: {action:?}"
        );
    }
    let assign = build_stay_command(
        "prop1",
        3,
        Some(2),
        &intent(StayAction::AssignRoom {
            room_id: "r9".to_owned(),
            reason: String::new(),
        }),
    )
    .expect("assign envelope");
    assert_eq!(assign["operation"], "stay.assign");
    assert_eq!(assign["input"]["roomId"], "r9");
    assert_eq!(assign["input"]["expectedStayVersion"], 2);
    let mut bad_key = intent(StayAction::CheckIn);
    bad_key.key = "x".to_owned();
    assert!(matches!(
        build_stay_command("prop1", 3, Some(2), &bad_key),
        Err(PmsError::Invalid(_))
    ));
    assert!(matches!(
        build_stay_command("prop1", 0, Some(2), &intent(StayAction::CheckIn)),
        Err(PmsError::Unavailable(_))
    ));
    assert!(matches!(
        build_stay_command("prop1", 3, Some(0), &intent(StayAction::CheckIn)),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn parse_minor_bounds_hold() {
    assert_eq!(parse_minor(""), Some(0));
    assert_eq!(parse_minor("0"), Some(0));
    assert_eq!(parse_minor("250"), Some(25_000));
    assert_eq!(parse_minor("250.5"), Some(25_050));
    assert_eq!(parse_minor("250.50"), Some(25_050));
    assert_eq!(parse_minor(" 12 "), Some(1_200));
    assert_eq!(parse_minor("999999999.99"), Some(99_999_999_999));
    assert_eq!(parse_minor("-1"), None);
    assert_eq!(parse_minor("1.234"), None);
    assert_eq!(parse_minor(".5"), None);
    assert_eq!(parse_minor("abc"), None);
    assert_eq!(parse_minor("1000000000.00"), None);
}

#[test]
fn stay_state_gates_match_server() {
    for state in ["reserved", "in_house", "checked_out", "cancelled", "no_show", "completed"] {
        assert_eq!(can_check_in(state), state == "reserved", "{state}");
        assert_eq!(can_cancel(state), state == "reserved", "{state}");
        assert_eq!(can_no_show(state), state == "reserved", "{state}");
        assert_eq!(can_assign_room(state), state == "reserved", "{state}");
        assert_eq!(can_checkout(state), state == "in_house", "{state}");
        assert_eq!(can_move_room(state), state == "in_house", "{state}");
        assert_eq!(
            can_change_guest(state),
            state == "reserved" || state == "in_house",
            "{state}"
        );
    }
}

#[test]
fn filter_validation_rules_hold() {
    let stay = StayFilter::new(
        "reserved".to_owned(),
        "  q ".to_owned(),
        Some("2026-01-01".to_owned()),
        Some("2026-03-01".to_owned()),
    )
    .expect("stay filter");
    assert_eq!(stay.q, "q");
    assert!(StayFilter::new("bogus".to_owned(), String::new(), None, None).is_err());
    assert!(StayFilter::new(
        String::new(),
        String::new(),
        Some("2026-01-01".to_owned()),
        None
    )
    .is_err());
    assert!(StayFilter::new(
        String::new(),
        String::new(),
        Some("2026-03-01".to_owned()),
        Some("2026-01-01".to_owned())
    )
    .is_err());
    assert!(StayFilter::new(
        String::new(),
        String::new(),
        Some("2026-01-01".to_owned()),
        Some("2026-04-06".to_owned())
    )
    .is_err());
    assert!(StayFilter::new(
        String::new(),
        String::new(),
        Some("2026-02-30".to_owned()),
        Some("2026-03-01".to_owned())
    )
    .is_err());
    let room = RoomFilter::new(
        "clean".to_owned(),
        " 101 ".to_owned(),
        " A ".to_owned(),
        " 1 ".to_owned(),
        Some(String::new()),
        None,
        None,
    )
    .expect("room filter");
    assert_eq!(room.q, "101");
    assert_eq!(room.building, "A");
    assert_eq!(room.type_id, None);
    assert!(RoomFilter::new("bogus".to_owned(), String::new(), String::new(), String::new(), None, None, None).is_err());
    assert!(RoomFilter::new(
        String::new(),
        "x".repeat(201),
        String::new(),
        String::new(),
        None,
        None,
        None
    )
    .is_err());
}

#[test]
fn folio_lines_by_role_hold() {
    let folio = Folio {
        account_id: "ga1".to_owned(),
        state: "open".to_owned(),
        due_minor: Some(1_500),
        advance_minor: Some(500),
        deposit_minor: Some(200),
        currency: "THB".to_owned(),
    };
    assert!(folio_due_line(&folio).contains("Amount due 15.00 THB"));
    let held = Folio {
        due_minor: Some(0),
        ..folio.clone()
    };
    let held_line = folio_due_line(&held);
    assert!(held_line.contains("advance 5.00 THB"), "{held_line}");
    assert!(held_line.contains("remains to refund"), "{held_line}");
    let clear = Folio {
        due_minor: Some(0),
        advance_minor: Some(0),
        deposit_minor: Some(0),
        ..folio.clone()
    };
    assert_eq!(folio_due_line(&clear), "No amount is due on this folio.");
    let hidden = Folio {
        due_minor: None,
        advance_minor: None,
        deposit_minor: None,
        ..folio
    };
    assert!(folio_due_line(&hidden).contains("hidden for your role"));
}

#[test]
fn screens_lock_every_action_while_result_unknown() {
    let src = include_str!("../src/screens.rs");
    assert_eq!(src.matches("disabled: submitting || uncertain").count(), 8);
    assert_eq!(
        src.matches("disabled: state.submitting || state.uncertain").count(),
        20
    );
}

fn section_body(records: &str, meta: &str, data_extra: &str) -> String {
    format!(
        r##"{{"data":{{"properties":[],"snapshot":{{"property":{{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{{"currency":"THB"}}}} ,"records":{records},"listMeta":{meta}}},"defaultDate":"2026-01-01"{data_extra}}},"context":{{}}}}"##
    )
}

fn task_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"task","version":1,"updatedAt":100,"data":{{"roomId":"r1","type":"departure","date":"2026-01-01","state":"pending","priority":"urgent","assigneeId":"u2","checklist":["Bathroom"],"checked":[],"notes":"","completedBy":""}}}}"##
    )
}

fn shift_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"shift","version":2,"updatedAt":100,"data":{{"name":"Front till","userId":"u1","date":"2026-01-01","state":"open","opening":50000,"cash":25000,"counted":0,"variance":0,"handover":"","reviewedBy":""}}}}"##
    )
}

fn night_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"night","version":1,"updatedAt":100,"data":{{"date":"2025-12-31","state":"completed","message":""}}}}"##
    )
}

fn reservation_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"reservation","version":3,"updatedAt":100,"data":{{"number":"R-1","guestId":"g1","source":"direct","state":"confirmed"}}}}"##
    )
}

fn entry_json(id: &str) -> String {
    format!(
        r##"{{"id":"{id}","kind":"entry","version":1,"updatedAt":100,"data":{{"guestAccountId":"ga1","kind":"charge","date":"2026-01-01","description":"Minibar","reference":"ref1","net":900,"service":90,"tax":63,"total":1053}}}}"##
    )
}

#[test]
fn mock_new_sections_list_then_pick() {
    let mock = Mock::sample();
    let hk = run(mock.list_tasks_in(&RoomFilter::default(), None)).expect("tasks");
    assert_eq!(hk.items.len(), 1);
    assert_eq!(hk.rooms.len(), 2);
    assert_eq!(hk.staff.len(), 1);
    assert_eq!(hk.business_date, "2026-01-01");
    assert_eq!(pick_task(&hk, "t1"), Pick::Show("t1".to_owned()));
    assert_eq!(pick_task(&hk, "gone"), Pick::Missing("gone".to_owned()));
    let rows = task_rows(&hk);
    assert_eq!(rows[0].title, "Room 101 · After check-out");
    assert_eq!(rows[0].amount, "Urgent");
    assert_eq!(active_maintenance(&hk.blocks).len(), 1);
    let nights = run(mock.list_night_audits(None)).expect("nights");
    assert_eq!(pick_night(&nights, "n1"), Pick::Show("n1".to_owned()));
    assert!(can_start_night(&nights));
    let accounts = run(mock.list_guest_accounts_in(&AccountFilter::default(), None)).expect("accounts");
    assert_eq!(pick_account(&accounts, "ga1"), Pick::Show("ga1".to_owned()));
    assert!(account_due_line(&accounts.items[0]).contains("15.00 THB"));
    let reservations = run(mock.list_reservations_in(&ReservationFilter::default(), None)).expect("reservations");
    assert_eq!(pick_reservation(&reservations, "res1"), Pick::Show("res1".to_owned()));
    let rows = reservation_rows(&reservations);
    assert_eq!(rows[0].title, "R-1");
    assert!(rows[0].amount.contains("2026-01-03"), "{}", rows[0].amount);
}

#[test]
fn section_gates_match_server() {
    assert!(can_task_start("pending"));
    assert!(!can_task_start("working"));
    assert!(can_task_complete("working"));
    assert!(!can_task_complete("clean"));
    assert!(can_task_assign("clean"));
    assert!(!can_task_assign("done"));
    assert!(can_task_inspect("clean", "u2", "u1"));
    assert!(!can_task_inspect("clean", "u1", "u1"));
    assert!(!can_task_inspect("clean", "u2", ""));
    assert!(can_maintenance_close("maintenance", "active"));
    assert!(!can_maintenance_close("group", "active"));
    assert!(can_night_resume("blocked"));
    assert!(can_reservation_cancel("confirmed", false));
    assert!(!can_reservation_cancel("confirmed", true));
    assert!(can_reservation_no_show("confirmed"));
    assert!(!can_reservation_no_show("cancelled"));
    assert!(can_charge_add("open"));
    assert!(can_charge_add("credit"));
    assert!(!can_charge_add("closed"));
    assert!(can_housekeeping(&["pms.housekeeping".to_owned()]));
    assert!(can_inspect(&["pms.inspect".to_owned()]));
    assert!(can_maintenance(&["pms.maintenance".to_owned()]));
    assert!(can_audit(&["pms.audit".to_owned()]));
    assert!(can_cashier(&["pms.cashier".to_owned()]));
    assert!(can_reservations(&["pms.reservations".to_owned()]));
    assert!(can_financial(&["pms.reports".to_owned()]));
    assert!(!can_financial(&["pms.frontdesk".to_owned()]));
    assert_eq!(task_kind_label("arrival"), "Before arrival");
    assert_eq!(task_state_label("clean"), "Needs inspection");
}

#[test]
fn section_filter_validation_holds() {
    let res = ReservationFilter::new(
        "confirmed".to_owned(),
        " R-1 ".to_owned(),
        Some("2026-01-01".to_owned()),
        Some("2026-01-31".to_owned()),
    )
    .expect("reservation filter");
    assert_eq!(res.q, "R-1");
    assert!(ReservationFilter::new("open".to_owned(), String::new(), None, None).is_err());
    assert!(ReservationFilter::new(
        String::new(),
        String::new(),
        Some("2026-01-02".to_owned()),
        Some("2026-01-01".to_owned())
    )
    .is_err());
    let acct = AccountFilter::new("open".to_owned(), String::new(), None, None).expect("account filter");
    assert!(!acct.is_default());
    assert!(AccountFilter::new("credit".to_owned(), String::new(), None, None).is_err());
}

#[test]
fn section_intent_reuse_rules_hold() {
    let prev = SectionIntent {
        target_id: "t1".to_owned(),
        action: SectionAction::TaskStart {
            task_id: "t1".to_owned(),
            checked: Vec::new(),
            notes: String::new(),
        },
        key: "key-12345678".to_owned(),
    };
    let same = prev.action.clone();
    assert_eq!(
        next_section_intent(Some(prev.clone()), "t1", same.clone(), true),
        Some(prev.clone())
    );
    let changed = SectionAction::TaskStart {
        task_id: "t1".to_owned(),
        checked: vec!["Bathroom".to_owned()],
        notes: String::new(),
    };
    assert_eq!(next_section_intent(Some(prev.clone()), "t1", changed.clone(), true), None);
    let fresh = next_section_intent(Some(prev.clone()), "t1", changed.clone(), false)
        .expect("certain change mints");
    assert_ne!(fresh.key, prev.key);
    assert!(section_terms_changed(Some(&prev), "t1", &changed, true));
    assert!(section_terms_changed(Some(&prev), "t2", &same, true));
    assert!(!section_terms_changed(Some(&prev), "t1", &same, true));
    assert!(!section_terms_changed(Some(&prev), "t1", &changed, false));
}

fn section_intent(target: &str, action: SectionAction) -> SectionIntent {
    SectionIntent {
        target_id: target.to_owned(),
        action,
        key: "key-12345678".to_owned(),
    }
}

#[test]
fn section_command_envelope_and_validation_hold() {
    let create = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "r1",
            SectionAction::TaskCreate {
                room_id: "r1".to_owned(),
                kind: "departure".to_owned(),
                date: "2026-01-01".to_owned(),
            },
        ),
    )
    .expect("task create");
    assert_eq!(create["operation"], "task.create");
    assert_eq!(create["input"]["roomId"], "r1");
    assert_eq!(create["input"]["type"], "departure");
    let start = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent(
            "t1",
            SectionAction::TaskStart {
                task_id: "t1".to_owned(),
                checked: vec!["Bathroom".to_owned()],
                notes: " ok ".to_owned(),
            },
        ),
    )
    .expect("task start");
    assert_eq!(start["input"]["checked"][0], "Bathroom");
    assert_eq!(start["input"]["notes"], "ok");
    let night = build_section_command(
        "prop1",
        3,
        None,
        &section_intent("", SectionAction::NightStart),
    )
    .expect("night start");
    assert_eq!(night["operation"], "night.start");
    assert!(night["input"].as_object().expect("input object").is_empty());
    let cancel = build_section_command(
        "prop1",
        3,
        Some(4),
        &section_intent(
            "res1",
            SectionAction::ReservationCancel {
                reservation_id: "res1".to_owned(),
                reason: " guest asked ".to_owned(),
            },
        ),
    )
    .expect("reservation cancel");
    assert_eq!(cancel["input"]["fee"], 0);
    assert_eq!(cancel["input"]["expectedReservationVersion"], 4);
    let charge = build_section_command(
        "prop1",
        3,
        Some(1),
        &section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: 25_050,
                description: " Minibar ".to_owned(),
            },
        ),
    )
    .expect("charge add");
    assert_eq!(charge["input"]["guestAccountId"], "ga1");
    assert_eq!(charge["input"]["price"], 25_050);
    assert_eq!(charge["input"]["description"], "Minibar");
    let created = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::ReservationCreate {
                guest_id: None,
                guest: Some(ReservationGuestInput {
                    name: "Ada".to_owned(),
                    email: "ada@example.com".to_owned(),
                    phone: "0812345678".to_owned(),
                }),
                source: "direct".to_owned(),
                rooms: vec![ReservationLineInput {
                    type_id: "deluxe".to_owned(),
                    rate_id: "rate1".to_owned(),
                    arrival: "2026-01-10".to_owned(),
                    departure: "2026-01-12".to_owned(),
                    adults: 2,
                    quantity: 1,
                }],
            },
        ),
    )
    .expect("reservation create");
    assert_eq!(created["operation"], "reservation.create");
    assert_eq!(created["input"]["guest"]["name"], "Ada");
    assert_eq!(created["input"]["rooms"][0]["rateId"], "rate1");
}

#[test]
fn section_command_rejects_bad_terms() {
    let bad: Vec<(Option<i64>, SectionIntent)> = vec![
        (None, section_intent("r1", SectionAction::TaskCreate { room_id: "r1".to_owned(), kind: "bogus".to_owned(), date: "2026-01-01".to_owned() })),
        (None, section_intent("r1", SectionAction::TaskCreate { room_id: "r1".to_owned(), kind: "arrival".to_owned(), date: "2026-02-30".to_owned() })),
        (Some(1), section_intent("t1", SectionAction::TaskAssign { task_id: "t1".to_owned(), assignee_id: String::new(), priority: "normal".to_owned() })),
        (Some(1), section_intent("t1", SectionAction::TaskAssign { task_id: "t1".to_owned(), assignee_id: "u2".to_owned(), priority: "high".to_owned() })),
        (Some(1), section_intent("tX", SectionAction::TaskInspect { task_id: "t1".to_owned() })),
        (None, section_intent("r1", SectionAction::MaintenanceOpen { room_id: "r1".to_owned(), from: "2026-01-10".to_owned(), to: "2026-01-01".to_owned(), reason: "leak".to_owned() })),
        (Some(1), section_intent("res1", SectionAction::ReservationCancel { reservation_id: "res1".to_owned(), reason: "no".to_owned() })),
        (Some(1), section_intent("res1", SectionAction::ReservationNoShow { reservation_id: "res1".to_owned(), reason: " ".to_owned() })),
        (Some(1), section_intent("ga1", SectionAction::ChargeAdd { account_id: "ga1".to_owned(), price_minor: 0, description: "Minibar".to_owned() })),
        (None, section_intent("", SectionAction::ReservationCreate { guest_id: None, guest: None, source: "direct".to_owned(), rooms: vec![ReservationLineInput { type_id: "deluxe".to_owned(), rate_id: "rate1".to_owned(), arrival: "2026-01-10".to_owned(), departure: "2026-01-12".to_owned(), adults: 2, quantity: 1 }] })),
        (None, section_intent("", SectionAction::ReservationCreate { guest_id: Some("g1".to_owned()), guest: None, source: "direct".to_owned(), rooms: vec![ReservationLineInput { type_id: "deluxe".to_owned(), rate_id: "rate1".to_owned(), arrival: "2026-01-12".to_owned(), departure: "2026-01-12".to_owned(), adults: 2, quantity: 1 }] })),
        (None, section_intent("", SectionAction::ReservationCreate { guest_id: None, guest: Some(ReservationGuestInput { name: "Ada".to_owned(), email: "not-an-email".to_owned(), phone: "081".to_owned() }), source: "direct".to_owned(), rooms: vec![ReservationLineInput { type_id: "deluxe".to_owned(), rate_id: "rate1".to_owned(), arrival: "2026-01-10".to_owned(), departure: "2026-01-12".to_owned(), adults: 2, quantity: 1 }] })),
    ];
    for (version, intent) in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, version, &intent),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {intent:?}"
        );
    }
    let mut wrong_target = section_intent("t1", SectionAction::NightStart);
    wrong_target.target_id = "x".to_owned();
    assert!(matches!(
        build_section_command("prop1", 3, None, &wrong_target),
        Err(PmsError::Invalid(_))
    ));
}

#[test]
fn today_helpers_count_and_filter() {
    let mock = Mock::sample();
    let view = run(mock.today()).expect("today view");
    let counts = today_counts(&view);
    assert_eq!(counts.guests_in_house, 1);
    assert_eq!(counts.arriving_today, 0);
    assert_eq!(counts.departing_today, 0);
    assert_eq!(counts.arrivals_queue, 0);
    assert_eq!(counts.open_tasks, 1);
    assert_eq!(counts.balances_due, Some(1));
    assert!(today_stays(&view).is_empty());
    assert_eq!(room_label(&view.rooms, "r1"), "101");
    assert_eq!(room_label(&view.rooms, "gone"), "gone");
    assert_eq!(staff_label(&mock.staff, ""), "Unassigned");
    let filtered = filter_tasks(&view.tasks, "pending", "");
    assert_eq!(filtered.len(), 1);
    assert!(filter_tasks(&view.tasks, "done", "").is_empty());
    assert!(filter_tasks(&view.tasks, "", "u1").is_empty());
    let linked = linked_stays("res1", &mock.stays);
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].id, "s1");
    let rates = vec![
        RateOption { id: "rate1".to_owned(), name: "A".to_owned(), type_id: "deluxe".to_owned(), active: true },
        RateOption { id: "rate2".to_owned(), name: "B".to_owned(), type_id: "standard".to_owned(), active: true },
        RateOption { id: "rate3".to_owned(), name: "C".to_owned(), type_id: "deluxe".to_owned(), active: false },
    ];
    assert_eq!(rates_for_type(&rates, "deluxe").len(), 1);
    assert_eq!(rates_for_type(&rates, "").len(), 2);
}

#[test]
fn http_list_tasks_parse_page() {
    let records = format!(
        "[{},{},{}]",
        task_json("t1"),
        room_row("r1", room_data()),
        r#"{"id":"b1","kind":"block","version":1,"updatedAt":100,"data":{"name":"Repair","roomId":"r1","from":"2026-01-01","to":"2026-01-02","kind":"maintenance","state":"active"}}"#
    );
    let body = section_body(
        &records,
        &meta(r#"["t1"]"#, false),
        r#","permissions":["pms.housekeeping","pms.inspect"],"userId":"u1","staff":[{"id":"u2","name":"Bea"}]"#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_tasks_in(&RoomFilter::default(), None)).expect("tasks");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].kind, "departure");
    assert_eq!(page.items[0].priority, "urgent");
    assert_eq!(page.items[0].assignee_id, "u2");
    assert_eq!(page.rooms.len(), 1);
    assert_eq!(page.blocks.len(), 1);
    assert_eq!(page.staff[0].name, "Bea");
    assert_eq!(page.user_id, "u1");
    assert_eq!(page.business_date, "2026-01-01");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=housekeeping"
    );
    let bad_task = format!(
        r##"{{"id":"t1","kind":"task","version":1,"updatedAt":100,"data":{{"type":"departure","date":"2026-01-01","state":"pending"}}}}"##
    );
    let body = section_body(
        &format!("[{bad_task}]"),
        &meta(r#"["t1"]"#, false),
        r#","permissions":[],"userId":"u1","staff":[]"#,
    );
    let port = http(Rec::new(200, &body));
    assert!(matches!(
        run(port.list_tasks_in(&RoomFilter::default(), None)),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn http_list_nights_parse_page_and_day_controls() {
    let controls = r#","dayControls":{"businessDate":"2026-01-01","blockers":[],"openBills":2,"pendingPayments":1,"openShifts":0,"directSalesMinor":1000,"roomChargesMinor":2000,"cashReceivedMinor":3000,"verifiedTransferMinor":0,"stockValueMinor":500,"stockLedgerMinor":500},"permissions":["pms.audit"]"#;
    let body = section_body(
        &format!("[{}]", night_json("n1")),
        &meta(r#"["n1"]"#, false),
        controls,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_night_audits(None)).expect("nights");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].state, "completed");
    let day = page.day_controls.as_ref().expect("controls");
    assert_eq!(day.open_bills, 2);
    assert_eq!(day.room_charges_minor, 2000);
    assert!(day.blockers.is_empty());
    assert!(can_start_night(&page));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=night-audit&dayControls=1"
    );
    let broken = section_body(
        &format!("[{}]", night_json("n1")),
        &meta(r#"["n1"]"#, false),
        r#","dayControls":{"businessDate":"2026-01-01","openBills":2},"permissions":["pms.audit"]"#,
    );
    let port = http(Rec::new(200, &broken));
    assert!(matches!(
        run(port.list_night_audits(None)),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn http_today_parse_dashboard() {
    let records = format!(
        "[{},{},{},{}]",
        room_row("r1", room_data()),
        stay_row("s1", stay_data()),
        task_json("t1"),
        account_row(
            "ga1",
            r#"{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":0,"deposit":0}"#
        )
    );
    let body = section_body(
        &records,
        "null",
        r#","permissions":["pms.cashier"],"userId":"u1""#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let view = run(port.today()).expect("today");
    assert_eq!(view.business_date, "2026-01-01");
    assert_eq!(view.rooms.len(), 1);
    assert_eq!(view.stays.len(), 1);
    assert_eq!(view.tasks.len(), 1);
    assert_eq!(view.accounts[0].due_minor, Some(1500));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=dashboard"
    );
    let counts = today_counts(&view);
    assert_eq!(counts.guests_in_house, 1);
    assert_eq!(counts.balances_due, Some(1));
}

#[test]
fn http_list_reservations_parse_page() {
    let records = format!(
        "[{},{},{},{}]",
        reservation_json("res1"),
        stay_row(
            "s1",
            r#"{"reservationId":"res1","guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"reserved","prices":[{"date":"2026-01-01","net":100,"service":10,"tax":7,"total":117}]}"#
        ),
        guest_row("g1", "Ada"),
        r#"{"id":"deluxe","kind":"room_type","version":1,"updatedAt":100,"data":{"name":"Deluxe","capacity":2,"amenities":""}},{"id":"rate1","kind":"rate","version":1,"updatedAt":100,"data":{"name":"Standard nightly","typeId":"deluxe","active":true}}"#
    );
    let body = section_body(
        &records,
        &meta(r#"["res1"]"#, true).replace("\"page\":0", "\"page\":1"),
        r#","permissions":["pms.reservations"],"userId":"u1""#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let filter = ReservationFilter::new("confirmed".to_owned(), "R-1".to_owned(), None, None)
        .expect("filter");
    let page = run(port.list_reservations_in(&filter, Some("1"))).expect("reservations");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].number, "R-1");
    assert_eq!(page.items[0].guest_name, "Ada");
    assert!(!page.items[0].has_booking_policy);
    assert_eq!(page.stays.len(), 1);
    assert_eq!(page.stays[0].reservation_id, "res1");
    assert_eq!(page.room_types[0].name, "Deluxe");
    assert_eq!(page.rates[0].type_id, "deluxe");
    assert_eq!(page.next_cursor.as_deref(), Some("2"));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=reservations&status=confirmed&q=R-1&page=1"
    );
}

#[test]
fn http_get_reservation_and_account_details() {
    let records = format!(
        "[{},{},{},{}]",
        reservation_json("res1"),
        stay_row(
            "s1",
            r#"{"reservationId":"res1","guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"reserved","prices":[]}"#
        ),
        guest_row("g1", "Ada"),
        room_row("r1", room_data())
    );
    let body = detail_body(&records, r#"["pms.reservations"]"#);
    let port = http(Rec::new(200, &body));
    let detail = run(port.get_reservation("res1"))
        .expect("reservation")
        .expect("some reservation");
    assert_eq!(detail.reservation.guest_name, "Ada");
    assert_eq!(detail.stays.len(), 1);
    assert_eq!(detail.rooms.len(), 1);
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_reservation("s1")).expect("wrong kind"), None);
    let account_records = format!(
        "[{},{}]",
        account_row(
            "ga1",
            r#"{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}"#
        ),
        entry_json("e1")
    );
    let body = detail_body(&account_records, r#"["pms.cashier"]"#);
    let port = http(Rec::new(200, &body));
    let detail = run(port.get_guest_account("ga1"))
        .expect("account")
        .expect("some account");
    assert_eq!(detail.account.due_minor, Some(1500));
    assert_eq!(detail.entries.len(), 1);
    assert_eq!(detail.entries[0].total_minor, 1053);
    assert_eq!(detail.entries[0].description, "Minibar");
    let body = detail_body(&account_records, r#"["pms.frontdesk"]"#);
    let port = http(Rec::new(200, &body));
    let detail = run(port.get_guest_account("ga1"))
        .expect("account")
        .expect("some account");
    assert_eq!(detail.account.due_minor, None);
    assert!(account_due_line(&detail.account).contains("hidden"));
}

#[test]
fn http_list_accounts_parse_by_role() {
    let records = format!(
        "[{}]",
        account_row(
            "ga1",
            r#"{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}"#
        )
    );
    let body = section_body(
        &records,
        &meta(r#"["ga1"]"#, false),
        r#","permissions":["pms.cashier"],"userId":"u1""#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_guest_accounts_in(&AccountFilter::default(), None)).expect("accounts");
    assert_eq!(page.items[0].due_minor, Some(1500));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=guest-accounts"
    );
}

#[test]
fn http_section_action_task_uses_detail_facts() {
    let detail = detail_body(&format!("[{}]", task_json("t1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent(
        "t1",
        SectionAction::TaskStart {
            task_id: "t1".to_owned(),
            checked: Vec::new(),
            notes: String::new(),
        },
    );
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=t1"
    );
    assert!(calls[1].0.contains(r#""operation":"task.start""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_night_start_uses_list_facts() {
    let list_body = section_body(
        &format!("[{}]", night_json("n1")),
        &meta(r#"["n1"]"#, false),
        r#","permissions":["pms.audit"],"userId":"u1""#,
    );
    let rec = RouteRec::new(
        vec![("section=night-audit".to_owned(), ok(200, &list_body))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent("", SectionAction::NightStart);
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=night-audit"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"night.start""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""input":{}"#), "{}", calls[1].0);
}

#[test]
fn http_get_task_and_night_details() {
    let body = detail_body(&format!("[{}]", task_json("t1")), "[]");
    let port = http(Rec::new(200, &body));
    let task = run(port.get_task("t1")).expect("task").expect("some task");
    assert_eq!(task.state, "pending");
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_night("t1")).expect("wrong kind"), None);
    let body = detail_body(&format!("[{}]", night_json("n1")), "[]");
    let port = http(Rec::new(200, &body));
    let night = run(port.get_night("n1")).expect("night").expect("some night");
    assert_eq!(night.date, "2025-12-31");
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(run(port.get_task("gone")).expect("missing"), None);
}

fn route_account(id: &str, reservation_id: &str, state: &str) -> GuestAccount {
    GuestAccount {
        id: id.to_owned(),
        name: format!("Bill {id}"),
        guest_id: "g1".to_owned(),
        reservation_id: reservation_id.to_owned(),
        state: state.to_owned(),
        due_minor: Some(0),
        advance_minor: Some(0),
        deposit_minor: Some(0),
        currency: "THB".to_owned(),
    }
}

fn route_stay(state: &str, reservation_id: &str) -> Stay {
    Stay {
        id: "s1".to_owned(),
        state: state.to_owned(),
        guest_id: "g1".to_owned(),
        reservation_id: reservation_id.to_owned(),
        room_id: "r1".to_owned(),
        arrival: "2026-01-01".to_owned(),
        departure: "2026-01-03".to_owned(),
        adults: 2,
        total_minor: 0,
        currency: "THB".to_owned(),
        permissions: vec!["pms.frontdesk".to_owned()],
    }
}

#[test]
fn route_gate_matches_server_stay_states() {
    assert!(can_route_guest_account("reserved"));
    assert!(can_route_guest_account("in_house"));
    for state in ["checked_out", "cancelled", "no_show", "completed", "arrivals", ""] {
        assert!(!can_route_guest_account(state), "{state}");
    }
    assert_eq!(
        StayAction::RouteGuestAccount {
            guest_account_id: "ga2".to_owned()
        }
        .operation(),
        "stay.route_guest_account"
    );
}

#[test]
fn route_account_options_keep_same_booking_open_bills() {
    let stay = route_stay("in_house", "res1");
    let accounts = vec![
        route_account("ga1", "res1", "open"),
        route_account("ga2", "res1", "credit"),
        route_account("ga3", "res1", "closed"),
        route_account("ga4", "res2", "open"),
    ];
    let options = route_account_options(&accounts, &stay);
    let ids: Vec<&str> = options.iter().map(|account| account.id.as_str()).collect();
    assert_eq!(ids, vec!["ga1", "ga2"]);
    assert_eq!(route_account_label(&options[0]), "Bill ga1 · Open");
    let mut unnamed = route_account("ga9", "res1", "open");
    unnamed.name = String::new();
    assert_eq!(route_account_label(&unnamed), "ga9 · Open");
    assert!(route_account_options(&accounts, &route_stay("in_house", "")).is_empty());
    assert!(route_account_options(&[], &stay).is_empty());
}

#[test]
fn build_route_command_matches_server_wire_shape() {
    let want = intent(StayAction::RouteGuestAccount {
        guest_account_id: "ga2".to_owned(),
    });
    let command = build_stay_command("prop1", 3, Some(2), &want).expect("command");
    assert_eq!(
        command,
        serde_json::json!({
            "operation": "stay.route_guest_account",
            "propertyId": "prop1",
            "expectedVersion": 3,
            "input": {"id": "s1", "guestAccountId": "ga2"},
        })
    );
    for bad_id in ["", "ga\n2", "ga\u{1}2"] {
        let bad = intent(StayAction::RouteGuestAccount {
            guest_account_id: bad_id.to_owned(),
        });
        assert_eq!(
            build_stay_command("prop1", 3, Some(2), &bad),
            Err(PmsError::Invalid(
                "choose a guest account for this stay".to_owned()
            )),
            "{bad_id:?}"
        );
    }
    let long = intent(StayAction::RouteGuestAccount {
        guest_account_id: "g".repeat(129),
    });
    assert_eq!(
        build_stay_command("prop1", 3, Some(2), &long),
        Err(PmsError::Invalid(
            "choose a guest account for this stay".to_owned()
        ))
    );
}

#[test]
fn http_route_action_posts_guest_account_route() {
    let detail = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = intent(StayAction::RouteGuestAccount {
        guest_account_id: "ga2".to_owned(),
    });
    let data = run(port.stay_action(&want)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].0.contains(r#""operation":"stay.route_guest_account""#));
    assert!(calls[1].0.contains(r#""guestAccountId":"ga2""#));
    assert!(calls[1].0.contains(r#""id":"s1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

fn cashier_shift(id: &str, user_id: &str, state: &str) -> Shift {
    Shift {
        id: id.to_owned(),
        name: "Front till".to_owned(),
        user_id: user_id.to_owned(),
        date: "2026-01-01".to_owned(),
        state: state.to_owned(),
        opening_minor: 50_000,
        cash_minor: 25_000,
        counted_minor: 0,
        variance_minor: 0,
        handover: String::new(),
        reviewed_by: String::new(),
    }
}

fn cashier_page(items: Vec<Shift>, permissions: Vec<String>, user_id: &str) -> CashierPage {
    CashierPage {
        items,
        next_cursor: None,
        permissions,
        user_id: user_id.to_owned(),
        business_date: "2026-01-01".to_owned(),
        property_state: "open".to_owned(),
        currency: "THB".to_owned(),
        staff: vec![StaffOption {
            id: "u1".to_owned(),
            name: "Ada".to_owned(),
        }],
    }
}

#[test]
fn cashier_gates_follow_role_and_shift_state() {
    let own_open = cashier_page(
        vec![cashier_shift("sh1", "u1", "open")],
        vec!["pms.cashier".to_owned()],
        "u1",
    );
    assert!(own_open_shift(&own_open));
    assert!(!can_open_shift(&own_open));
    let others_open = cashier_page(
        vec![cashier_shift("sh1", "u2", "open")],
        vec!["pms.cashier".to_owned()],
        "u1",
    );
    assert!(!own_open_shift(&others_open));
    assert!(can_open_shift(&others_open));
    let no_perm = cashier_page(
        vec![cashier_shift("sh1", "u2", "open")],
        vec!["pms.frontdesk".to_owned()],
        "u1",
    );
    assert!(!can_open_shift(&no_perm));
    let no_user = cashier_page(vec![cashier_shift("sh1", "u2", "open")], vec!["pms.cashier".to_owned()], "");
    assert!(!can_open_shift(&no_user));
    assert!(can_shift_close("open"));
    assert!(!can_shift_close("closed"));
    assert!(!can_shift_close("reviewed"));
    assert!(can_shift_review("closed", "u2", "u1"));
    assert!(!can_shift_review("closed", "u1", "u1"));
    assert!(!can_shift_review("open", "u2", "u1"));
    assert!(!can_shift_review("closed", "u2", ""));
    assert!(can_approve(&["pms.approve".to_owned()]));
    assert!(!can_approve(&["pms.cashier".to_owned()]));
    assert_eq!(shift_state_label("open"), "Open");
    assert_eq!(shift_state_label("reviewed"), "Reviewed");
}

#[test]
fn cashier_rows_and_pick_use_page_facts() {
    let page = cashier_page(
        vec![cashier_shift("sh1", "u1", "open")],
        vec!["pms.cashier".to_owned()],
        "u1",
    );
    let rows = shift_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Front till");
    assert_eq!(rows[0].sub, "2026-01-01 · Open · Ada");
    assert_eq!(rows[0].amount, "250.00 THB");
    assert_eq!(pick_shift(&page, "sh1"), Pick::Show("sh1".to_owned()));
    assert_eq!(pick_shift(&page, "gone"), Pick::Missing("gone".to_owned()));
    assert!(find_shift(&page, "sh1").is_some());
    assert!(find_shift(&page, "gone").is_none());
}

#[test]
fn signed_minor_parses_cash_movements() {
    assert_eq!(parse_signed_minor("-250.50"), Some(-25_050));
    assert_eq!(parse_signed_minor("250.5"), Some(25_050));
    assert_eq!(parse_signed_minor("+3"), Some(300));
    assert_eq!(parse_signed_minor("-0"), Some(0));
    assert_eq!(parse_signed_minor(""), Some(0));
    assert_eq!(parse_signed_minor("abc"), None);
    assert_eq!(parse_signed_minor("1.234"), None);
    assert_eq!(parse_signed_minor("--5"), None);
}

#[test]
fn cashier_section_commands_envelope_and_validation_hold() {
    let open = build_section_command(
        "prop1",
        3,
        None,
        &section_intent(
            "",
            SectionAction::ShiftOpen {
                name: " Front till ".to_owned(),
                opening_minor: 50_000,
            },
        ),
    )
    .expect("shift open");
    assert_eq!(open["operation"], "shift.open");
    assert_eq!(open["input"]["name"], "Front till");
    assert_eq!(open["input"]["opening"], 50_000);
    let cash_move = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent(
            "sh1",
            SectionAction::CashMove {
                shift_id: "sh1".to_owned(),
                amount_minor: -25_000,
                reason: " bank deposit ".to_owned(),
            },
        ),
    )
    .expect("cash move");
    assert_eq!(cash_move["operation"], "cash.move");
    assert_eq!(cash_move["input"]["shiftId"], "sh1");
    assert_eq!(cash_move["input"]["amount"], -25_000);
    assert_eq!(cash_move["input"]["reason"], "bank deposit");
    let close = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent(
            "sh1",
            SectionAction::ShiftClose {
                shift_id: "sh1".to_owned(),
                counted_minor: 24_900,
                handover: " till counted ".to_owned(),
            },
        ),
    )
    .expect("shift close");
    assert_eq!(close["operation"], "shift.close");
    assert_eq!(close["input"]["id"], "sh1");
    assert_eq!(close["input"]["counted"], 24_900);
    assert_eq!(close["input"]["handover"], "till counted");
    let review = build_section_command(
        "prop1",
        3,
        Some(2),
        &section_intent("sh1", SectionAction::ShiftReview { shift_id: "sh1".to_owned() }),
    )
    .expect("shift review");
    assert_eq!(review["operation"], "shift.review");
    assert_eq!(review["input"]["id"], "sh1");
    let bad: Vec<(Option<i64>, SectionIntent)> = vec![
        (None, section_intent("", SectionAction::ShiftOpen { name: " ".to_owned(), opening_minor: 0 })),
        (None, section_intent("", SectionAction::ShiftOpen { name: "Till".to_owned(), opening_minor: -1 })),
        (Some(2), section_intent("sh1", SectionAction::CashMove { shift_id: "sh1".to_owned(), amount_minor: 0, reason: "deposit".to_owned() })),
        (Some(2), section_intent("sh1", SectionAction::CashMove { shift_id: "sh1".to_owned(), amount_minor: 1_000_000_000, reason: "deposit".to_owned() })),
        (Some(2), section_intent("sh1", SectionAction::CashMove { shift_id: "sh1".to_owned(), amount_minor: 100, reason: " ".to_owned() })),
        (Some(2), section_intent("sh1", SectionAction::ShiftClose { shift_id: "sh1".to_owned(), counted_minor: -1, handover: String::new() })),
        (Some(2), section_intent("shX", SectionAction::ShiftReview { shift_id: "sh1".to_owned() })),
    ];
    for (version, intent) in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, version, &intent),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {intent:?}"
        );
    }
}

#[test]
fn http_list_cashier_parses_shifts_and_gates() {
    let body = section_body(
        &format!("[{}]", shift_json("sh1")),
        &meta(r#"["sh1"]"#, false),
        r#","permissions":["pms.cashier"],"userId":"u1","staff":[{"id":"u1","name":"Ada"}]"#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_cashier(None)).expect("cashier page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].name, "Front till");
    assert_eq!(page.items[0].cash_minor, 25_000);
    assert_eq!(page.items[0].opening_minor, 50_000);
    assert_eq!(page.user_id, "u1");
    assert_eq!(page.business_date, "2026-01-01");
    assert_eq!(page.staff[0].name, "Ada");
    assert!(own_open_shift(&page));
    assert!(!can_open_shift(&page));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=cashier"
    );
    let broken = section_body(
        &format!("[{}]", shift_json("sh1")),
        &meta(r#"["sh1"]"#, false),
        r#","permissions":["pms.cashier"],"userId":"u1","staff":[]"#,
    );
    let broken = broken.replace(r#""cash":25000"#, "");
    let port = http(Rec::new(200, &broken));
    assert!(matches!(
        run(port.list_cashier(None)),
        Err(PmsError::Unavailable(_))
    ));
}

#[test]
fn http_get_shift_detail_and_wrong_kind() {
    let body = detail_body(&format!("[{}]", shift_json("sh1")), "[]");
    let port = http(Rec::new(200, &body));
    let shift = run(port.get_shift("sh1")).expect("shift").expect("some shift");
    assert_eq!(shift.state, "open");
    assert_eq!(shift.cash_minor, 25_000);
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_night("sh1")).expect("wrong kind"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(run(port.get_shift("gone")).expect("missing"), None);
}

#[test]
fn http_section_action_shift_open_uses_cashier_list_facts() {
    let list_body = section_body(
        "[]",
        &meta("[]", false),
        r#","permissions":["pms.cashier"],"userId":"u1","staff":[]"#,
    );
    let rec = RouteRec::new(
        vec![("section=cashier".to_owned(), ok(200, &list_body))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent(
        "",
        SectionAction::ShiftOpen {
            name: "Front till".to_owned(),
            opening_minor: 50_000,
        },
    );
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=cashier"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"shift.open""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""name":"Front till""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""opening":50000"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_cash_move_uses_shift_detail_facts() {
    let detail = detail_body(&format!("[{}]", shift_json("sh1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent(
        "sh1",
        SectionAction::CashMove {
            shift_id: "sh1".to_owned(),
            amount_minor: -25_000,
            reason: "bank deposit".to_owned(),
        },
    );
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=sh1"
    );
    assert!(calls[1].0.contains(r#""operation":"cash.move""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""shiftId":"sh1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""amount":-25000"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn mock_port_without_cashier_fails_closed() {
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.list_cashier(None)),
        Err(PmsError::Invalid(_))
    ));
    assert!(matches!(
        run(mock.get_shift("sh1")),
        Err(PmsError::Invalid(_))
    ));
}

fn guest_full_data() -> &'static str {
    r#"{"name":"Ada","email":"ada@example.com","phone":"+66812345678","nationality":"Thai","documentRef":"Passport-1","notes":"Quiet room","preferredLanguage":"en","roomPreference":"High floor","serviceRequests":[{"id":"sr1","text":"Extra towels","state":"open","createdAt":100,"createdBy":"u1","updatedAt":100,"updatedBy":"u1"},{"id":"sr2","text":"Late checkout","state":"completed","createdAt":100,"createdBy":"u1","updatedAt":100,"updatedBy":"u1"}]}"#
}

fn directory_row(id: &str, data: &str) -> String {
    format!(r#"{{"id":"{id}","kind":"guest","version":1,"updatedAt":100,"data":{data}}}"#)
}

fn guest_save(id: Option<&str>) -> SectionAction {
    SectionAction::GuestSave {
        id: id.map(str::to_owned),
        name: "Ada".to_owned(),
        email: "ada@example.com".to_owned(),
        phone: "+66812345678".to_owned(),
        nationality: "Thai".to_owned(),
        document_ref: "Passport-1".to_owned(),
        notes: "Quiet room".to_owned(),
        preferred_language: Some("en".to_owned()),
        room_preference: Some("High floor".to_owned()),
    }
}

#[test]
fn mock_guest_list_then_pick() {
    let mock = Mock::sample();
    let page = run(mock.list_guests_in(&GuestFilter::default(), None)).expect("guest page");
    let rows = guest_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Ada");
    assert_eq!(rows[0].sub, "Thai · +66812345678 · en");
    assert_eq!(rows[0].amount, "1 open request");
    assert_eq!(pick_guest(&page, "g1"), Pick::Show("g1".to_owned()));
    assert_eq!(pick_guest(&page, "gone"), Pick::Missing("gone".to_owned()));
    assert!(find_guest(&page, "g1").is_some());
    let found = run(mock.get_guest("g1")).expect("guest read").expect("some guest");
    assert_eq!(found.email, "ada@example.com");
    assert_eq!(found.requests.len(), 2);
    assert_eq!(open_requests(&found).len(), 1);
    assert_eq!(open_requests(&found)[0].id, "sr1");
    assert_eq!(request_state_label("open"), "Open");
    assert_eq!(request_state_label("completed"), "Done");
    assert_eq!(request_state_label("cancelled"), "Cancelled");
    assert_eq!(request_state_label("weird"), "weird");
    assert_eq!(run(mock.get_guest("gone")).expect("missing read"), None);
}

#[test]
fn guest_gates_and_filter_hold() {
    let none: Vec<String> = Vec::new();
    assert!(!can_guests_view(&none));
    assert!(can_guests_view(&["pms.reservations".to_owned()]));
    assert!(can_guests_view(&["pms.frontdesk".to_owned()]));
    assert!(can_guests_view(&["pms.cashier".to_owned()]));
    assert!(can_guests_view(&["pms.reports".to_owned()]));
    assert!(!can_guests_view(&["pms.housekeeping".to_owned()]));
    assert!(can_guest_save(&["pms.reservations".to_owned()], "open"));
    assert!(can_guest_save(&["pms.reservations".to_owned()], "setup"));
    assert!(!can_guest_save(&["pms.reservations".to_owned()], "closing"));
    assert!(!can_guest_save(&["pms.frontdesk".to_owned()], "open"));
    assert!(!can_guest_save(&none, "open"));
    assert!(can_service_request(&["pms.frontdesk".to_owned()], "open"));
    assert!(!can_service_request(&["pms.frontdesk".to_owned()], "setup"));
    assert!(!can_service_request(&["pms.frontdesk".to_owned()], "closing"));
    assert!(!can_service_request(&["pms.reservations".to_owned()], "open"));
    assert!(can_edit_request("open"));
    assert!(!can_edit_request("completed"));
    assert!(!can_edit_request("cancelled"));
    assert!(GuestFilter::default().is_default());
    let filter = GuestFilter::new("  ada  ".to_owned()).expect("filter");
    assert_eq!(filter.q, "ada");
    assert!(!filter.is_default());
    assert!(matches!(
        GuestFilter::new("x".repeat(201)),
        Err(PmsError::Invalid(_))
    ));
}

#[test]
fn build_guest_save_command_shapes() {
    let update = section_intent("g1", guest_save(Some("g1")));
    let command = build_section_command("prop1", 3, Some(2), &update).expect("update");
    assert_eq!(command["operation"], "guest.save");
    assert_eq!(command["propertyId"], "prop1");
    assert_eq!(command["expectedVersion"], 3);
    assert_eq!(command["input"]["id"], "g1");
    assert_eq!(command["input"]["name"], "Ada");
    assert_eq!(command["input"]["documentRef"], "Passport-1");
    assert_eq!(command["input"]["preferredLanguage"], "en");
    let create = section_intent("", guest_save(None));
    let command = build_section_command("prop1", 3, None, &create).expect("create");
    assert_eq!(command["operation"], "guest.save");
    assert!(command["input"].get("id").is_none());
    let mut bare = guest_save(None);
    if let SectionAction::GuestSave {
        ref mut preferred_language,
        ref mut room_preference,
        ref mut email,
        ..
    } = bare
    {
        *preferred_language = Some("  ".to_owned());
        *room_preference = None;
        email.clear();
    }
    let command =
        build_section_command("prop1", 3, None, &section_intent("", bare)).expect("bare");
    assert_eq!(command["input"]["email"], "");
    assert!(command["input"].get("preferredLanguage").is_none());
    assert!(command["input"].get("roomPreference").is_none());
    let mut bad = guest_save(None);
    if let SectionAction::GuestSave { ref mut name, .. } = bad {
        *name = "  ".to_owned();
    }
    assert!(matches!(
        build_section_command("prop1", 3, None, &section_intent("", bad)),
        Err(PmsError::Invalid(_))
    ));
    let mut bad = guest_save(None);
    if let SectionAction::GuestSave { ref mut email, .. } = bad {
        *email = "ada@nodomain".to_owned();
    }
    assert!(matches!(
        build_section_command("prop1", 3, None, &section_intent("", bad)),
        Err(PmsError::Invalid(_))
    ));
    let mut bad = guest_save(None);
    if let SectionAction::GuestSave {
        ref mut preferred_language,
        ..
    } = bad
    {
        *preferred_language = Some("x".repeat(41));
    }
    assert!(matches!(
        build_section_command("prop1", 3, None, &section_intent("", bad)),
        Err(PmsError::Invalid(_))
    ));
    assert_eq!(update.action.operation(), "guest.save");
    assert_eq!(update.action.target_id(), Some("g1"));
    assert_eq!(update.action.target_kind(), Some("guest"));
    assert_eq!(create.action.target_kind(), None);
}

#[test]
fn build_service_request_command_shapes() {
    let add = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: None,
            text: " Extra towels ".to_owned(),
            state: "open".to_owned(),
        },
    );
    let command = build_section_command("prop1", 3, Some(1), &add).expect("add");
    assert_eq!(command["operation"], "guest.service_request");
    assert_eq!(command["input"]["guestId"], "g1");
    assert_eq!(command["input"]["text"], "Extra towels");
    assert_eq!(command["input"]["state"], "open");
    assert!(command["input"].get("requestId").is_none());
    let edit = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: Some("sr1".to_owned()),
            text: "Two towels".to_owned(),
            state: "completed".to_owned(),
        },
    );
    let command = build_section_command("prop1", 3, Some(1), &edit).expect("edit");
    assert_eq!(command["input"]["requestId"], "sr1");
    assert_eq!(command["input"]["state"], "completed");
    let new_done = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: None,
            text: "Towels".to_owned(),
            state: "completed".to_owned(),
        },
    );
    assert!(matches!(
        build_section_command("prop1", 3, Some(1), &new_done),
        Err(PmsError::Invalid(_))
    ));
    let blank = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: None,
            text: "  ".to_owned(),
            state: "open".to_owned(),
        },
    );
    assert!(matches!(
        build_section_command("prop1", 3, Some(1), &blank),
        Err(PmsError::Invalid(_))
    ));
    let bad_state = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: Some("sr1".to_owned()),
            text: "Towels".to_owned(),
            state: "pending".to_owned(),
        },
    );
    assert!(matches!(
        build_section_command("prop1", 3, Some(1), &bad_state),
        Err(PmsError::Invalid(_))
    ));
    assert_eq!(edit.action.target_id(), Some("g1"));
    assert_eq!(edit.action.target_kind(), Some("guest"));
}

#[test]
fn http_list_guests_parse_and_url() {
    let records = format!("[{}]", directory_row("g1", guest_full_data()));
    let body = section_body(
        &records,
        &meta(r#"["g1"]"#, true),
        r#","permissions":["pms.reservations","pms.frontdesk"],"userId":"u1""#,
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_guests_in(&GuestFilter::default(), None)).expect("guests");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].name, "Ada");
    assert_eq!(page.items[0].document_ref, "Passport-1");
    assert_eq!(page.items[0].preferred_language, "en");
    assert_eq!(page.items[0].requests.len(), 2);
    assert_eq!(page.items[0].requests[0].state, "open");
    assert_eq!(page.items[0].requests[1].state, "completed");
    assert_eq!(page.next_cursor.as_deref(), Some("1"));
    assert_eq!(page.property_state, "open");
    assert!(page.permissions.contains(&"pms.frontdesk".to_owned()));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=list&section=guests"
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let filter = GuestFilter::new("ada".to_owned()).expect("filter");
    let page = run(port.list_guests_in(&filter, Some("2"))).expect("guests");
    assert_eq!(page.items.len(), 1);
    let url = &rec.calls()[0].1;
    assert!(url.contains("section=guests"), "{url}");
    assert!(url.contains("q=ada"), "{url}");
    assert!(url.contains("page=2"), "{url}");
}

#[test]
fn http_list_guests_malformed_rows_fail() {
    let datas = [
        r#"{"email":"ada@example.com"}"#,
        r#"{"name":""}"#,
        r#"{"name":"Ada","email":3}"#,
        r#"{"name":"Ada","serviceRequests":"none"}"#,
        r#"{"name":"Ada","serviceRequests":[{"id":"sr1","text":"Towels","state":"pending"}]}"#,
        r#"{"name":"Ada","serviceRequests":[{"id":"sr1","state":"open"}]}"#,
        r#"{"name":"Ada","serviceRequests":[{"text":"Towels","state":"open"}]}"#,
    ];
    for data in datas {
        let records = format!("[{}]", directory_row("g1", data));
        let body = section_body(
            &records,
            &meta(r#"["g1"]"#, false),
            r#","permissions":["pms.reservations"],"userId":"u1""#,
        );
        let port = http(Rec::new(200, &body));
        let err = unavailable(run(port.list_guests_in(&GuestFilter::default(), None)));
        assert!(matches!(err, PmsError::Unavailable(_)), "data {data} gave {err:?}");
    }
    let records = format!(
        "[{}]",
        directory_row(
            "g1",
            r#"{"name":"Ada","serviceRequests":[{"id":"sr1","text":"Towels","state":"open"}]}"#
        )
    );
    let body = section_body(
        &records,
        &meta(r#"["g1"]"#, false),
        r#","permissions":["pms.reservations"],"userId":"u1""#,
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_guests_in(&GuestFilter::default(), None)).expect("guests");
    assert_eq!(page.items[0].email, "");
    assert_eq!(page.items[0].requests.len(), 1);
}

#[test]
fn http_get_guest_detail() {
    let body = detail_body(
        &format!("[{}]", directory_row("g1", guest_full_data())),
        r#"["pms.reservations"]"#,
    );
    let port = http(Rec::new(200, &body));
    let guest = run(port.get_guest("g1")).expect("guest").expect("some guest");
    assert_eq!(guest.name, "Ada");
    assert_eq!(guest.nationality, "Thai");
    assert_eq!(guest.requests.len(), 2);
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_guest("sr1")).expect("wrong kind"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(run(port.get_guest("gone")).expect("missing"), None);
}

#[test]
fn http_section_action_guest_save_update_uses_detail_facts() {
    let detail = detail_body(
        &format!("[{}]", directory_row("g1", guest_full_data())),
        "[]",
    );
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent("g1", guest_save(Some("g1")));
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=g1"
    );
    assert!(calls[1].0.contains(r#""operation":"guest.save""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert!(calls[1].0.contains(r#""name":"Ada""#));
    assert!(calls[1].0.contains(r#""documentRef":"Passport-1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_guest_create_uses_list_facts() {
    let records = format!("[{}]", directory_row("g1", guest_full_data()));
    let list_body = section_body(
        &records,
        &meta(r#"["g1"]"#, false),
        r#","permissions":["pms.reservations"],"userId":"u1""#,
    );
    let rec = RouteRec::new(
        vec![("section=guests".to_owned(), ok(200, &list_body))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent("", guest_save(None));
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=guests"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"guest.save""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert!(calls[1].0.contains(r#""roomPreference":"High floor""#));
    assert!(!calls[1].0.contains(r#""id":"g1""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_service_request_uses_detail_facts() {
    let detail = detail_body(
        &format!("[{}]", directory_row("g1", guest_full_data())),
        "[]",
    );
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let intent = section_intent(
        "g1",
        SectionAction::ServiceRequest {
            guest_id: "g1".to_owned(),
            request_id: None,
            text: "Extra towels".to_owned(),
            state: "open".to_owned(),
        },
    );
    let data = run(port.section_action(&intent)).expect("action");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].0.contains(r#""operation":"guest.service_request""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""guestId":"g1""#));
    assert!(calls[1].0.contains(r#""text":"Extra towels""#));
    assert!(!calls[1].0.contains("requestId"), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn build_stay_move_room_and_preview_checkout_hold() {
    let preview = build_stay_command("prop1", 3, Some(2), &intent(StayAction::PreviewCheckout))
        .expect("preview checkout");
    assert_eq!(
        preview,
        serde_json::json!({
            "operation": "stay.preview_checkout",
            "propertyId": "prop1",
            "expectedVersion": 3,
            "input": {"id": "s1"},
        })
    );
    let moved = intent(StayAction::MoveRoom {
        room_id: "r9".to_owned(),
        reason: " guest asked ".to_owned(),
    });
    assert_eq!(moved.action.operation(), "stay.move");
    let command = build_stay_command("prop1", 3, Some(2), &moved).expect("move room");
    assert_eq!(command["operation"], "stay.move");
    assert_eq!(command["input"]["roomId"], "r9");
    assert_eq!(command["input"]["reason"], "guest asked");
    assert_eq!(command["input"]["expectedStayVersion"], 2);
    let unversioned = build_stay_command("prop1", 3, None, &moved).expect("move without version");
    assert_eq!(unversioned["input"].get("expectedStayVersion"), None);
    for action in [
        StayAction::MoveRoom {
            room_id: String::new(),
            reason: "x".to_owned(),
        },
        StayAction::MoveRoom {
            room_id: "r".repeat(201),
            reason: "x".to_owned(),
        },
        StayAction::MoveRoom {
            room_id: "r9".to_owned(),
            reason: "x".repeat(2001),
        },
        StayAction::MoveRoom {
            room_id: "r\n9".to_owned(),
            reason: String::new(),
        },
    ] {
        assert!(
            matches!(
                build_stay_command("prop1", 3, Some(2), &intent(action.clone())),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {action:?}"
        );
    }
}

#[test]
fn build_section_task_complete_inspect_assign_hold() {
    let complete = section_intent(
        "t1",
        SectionAction::TaskComplete {
            task_id: "t1".to_owned(),
            checked: vec![" Bathroom ".to_owned(), "Floor".to_owned()],
            notes: " done ".to_owned(),
        },
    );
    assert_eq!(complete.action.operation(), "task.complete");
    assert_eq!(complete.action.target_id(), Some("t1"));
    assert_eq!(complete.action.target_kind(), Some("task"));
    let command = build_section_command("prop1", 3, Some(2), &complete).expect("task complete");
    assert_eq!(command["operation"], "task.complete");
    assert_eq!(command["input"]["id"], "t1");
    assert_eq!(command["input"]["checked"][0], "Bathroom");
    assert_eq!(command["input"]["checked"][1], "Floor");
    assert_eq!(command["input"]["notes"], "done");
    let inspect = section_intent(
        "t1",
        SectionAction::TaskInspect {
            task_id: "t1".to_owned(),
        },
    );
    let command = build_section_command("prop1", 3, Some(2), &inspect).expect("task inspect");
    assert_eq!(
        command,
        serde_json::json!({
            "operation": "task.inspect",
            "propertyId": "prop1",
            "expectedVersion": 3,
            "input": {"id": "t1"},
        })
    );
    let assign = section_intent(
        "t1",
        SectionAction::TaskAssign {
            task_id: "t1".to_owned(),
            assignee_id: "u2".to_owned(),
            priority: "urgent".to_owned(),
        },
    );
    let command = build_section_command("prop1", 3, Some(2), &assign).expect("task assign");
    assert_eq!(command["operation"], "task.assign");
    assert_eq!(command["input"]["assigneeId"], "u2");
    assert_eq!(command["input"]["priority"], "urgent");
    let bad: Vec<SectionIntent> = vec![
        section_intent(
            "t1",
            SectionAction::TaskComplete {
                task_id: "t1".to_owned(),
                checked: vec!["x".to_owned(); 201],
                notes: String::new(),
            },
        ),
        section_intent(
            "t1",
            SectionAction::TaskComplete {
                task_id: "t1".to_owned(),
                checked: vec!["x".repeat(2001)],
                notes: String::new(),
            },
        ),
        section_intent(
            "t1",
            SectionAction::TaskComplete {
                task_id: "t1".to_owned(),
                checked: Vec::new(),
                notes: "x".repeat(2001),
            },
        ),
        section_intent(
            "t1",
            SectionAction::TaskAssign {
                task_id: "t1".to_owned(),
                assignee_id: "u2".to_owned(),
                priority: String::new(),
            },
        ),
    ];
    for want in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, Some(2), &want),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {want:?}"
        );
    }
}

#[test]
fn build_section_maintenance_open_close_night_resume_hold() {
    let open = section_intent(
        "r1",
        SectionAction::MaintenanceOpen {
            room_id: "r1".to_owned(),
            from: "2026-01-01".to_owned(),
            to: "2026-01-01".to_owned(),
            reason: " leak ".to_owned(),
        },
    );
    assert_eq!(open.action.operation(), "maintenance.open");
    assert_eq!(open.action.target_kind(), Some("room"));
    let command = build_section_command("prop1", 3, None, &open).expect("maintenance open");
    assert_eq!(command["operation"], "maintenance.open");
    assert_eq!(command["input"]["roomId"], "r1");
    assert_eq!(command["input"]["from"], "2026-01-01");
    assert_eq!(command["input"]["to"], "2026-01-01");
    assert_eq!(command["input"]["reason"], "leak");
    let edge = section_intent(
        "r1",
        SectionAction::MaintenanceOpen {
            room_id: "r1".to_owned(),
            from: "2026-01-01".to_owned(),
            to: "2028-01-01".to_owned(),
            reason: "leak".to_owned(),
        },
    );
    assert!(
        build_section_command("prop1", 3, None, &edge).is_ok(),
        "730 days must pass"
    );
    let close = section_intent(
        "b1",
        SectionAction::MaintenanceClose {
            block_id: "b1".to_owned(),
        },
    );
    assert_eq!(close.action.operation(), "maintenance.close");
    assert_eq!(close.action.target_id(), Some("b1"));
    assert_eq!(close.action.target_kind(), Some("block"));
    let command = build_section_command("prop1", 3, Some(5), &close).expect("maintenance close");
    assert_eq!(command["input"], serde_json::json!({"id": "b1"}));
    let resume = section_intent(
        "n1",
        SectionAction::NightResume {
            night_id: "n1".to_owned(),
        },
    );
    assert_eq!(resume.action.operation(), "night.resume");
    assert_eq!(resume.action.target_id(), Some("n1"));
    assert_eq!(resume.action.target_kind(), Some("night"));
    let command = build_section_command("prop1", 3, Some(1), &resume).expect("night resume");
    assert_eq!(command["input"], serde_json::json!({"id": "n1"}));
    let bad: Vec<(Option<i64>, SectionIntent)> = vec![
        (
            None,
            section_intent(
                "r1",
                SectionAction::MaintenanceOpen {
                    room_id: "r1".to_owned(),
                    from: "2026-01-01".to_owned(),
                    to: "2026-01-02".to_owned(),
                    reason: " ".to_owned(),
                },
            ),
        ),
        (
            None,
            section_intent(
                "r1",
                SectionAction::MaintenanceOpen {
                    room_id: "r1".to_owned(),
                    from: "2026-02-30".to_owned(),
                    to: "2026-03-01".to_owned(),
                    reason: "leak".to_owned(),
                },
            ),
        ),
        (
            None,
            section_intent(
                "r1",
                SectionAction::MaintenanceOpen {
                    room_id: "r1".to_owned(),
                    from: "2026-01-01".to_owned(),
                    to: "2028-01-02".to_owned(),
                    reason: "leak".to_owned(),
                },
            ),
        ),
        (
            Some(5),
            section_intent(
                "bX",
                SectionAction::MaintenanceClose {
                    block_id: "b1".to_owned(),
                },
            ),
        ),
        (
            Some(1),
            section_intent(
                "nX",
                SectionAction::NightResume {
                    night_id: "n1".to_owned(),
                },
            ),
        ),
    ];
    for (version, want) in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, version, &want),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {want:?}"
        );
    }
}

#[test]
fn build_section_reservation_no_show_existing_guest_hold() {
    let line = ReservationLineInput {
        type_id: "deluxe".to_owned(),
        rate_id: "rate1".to_owned(),
        arrival: "2026-01-10".to_owned(),
        departure: "2026-01-12".to_owned(),
        adults: 2,
        quantity: 1,
    };
    let no_show = section_intent(
        "res1",
        SectionAction::ReservationNoShow {
            reservation_id: "res1".to_owned(),
            reason: " guest never arrived ".to_owned(),
        },
    );
    assert_eq!(no_show.action.operation(), "reservation.no_show");
    let command = build_section_command("prop1", 3, Some(4), &no_show).expect("reservation no-show");
    assert_eq!(command["operation"], "reservation.no_show");
    assert_eq!(command["input"]["id"], "res1");
    assert_eq!(command["input"]["reason"], "guest never arrived");
    assert_eq!(command["input"]["fee"], 0);
    assert_eq!(command["input"]["expectedVersion"], 4);
    assert_eq!(command["input"].get("expectedReservationVersion"), None);
    let created = section_intent(
        "",
        SectionAction::ReservationCreate {
            guest_id: Some("g1".to_owned()),
            guest: None,
            source: " direct ".to_owned(),
            rooms: vec![line.clone()],
        },
    );
    let command = build_section_command("prop1", 3, None, &created).expect("existing guest reservation");
    assert_eq!(command["operation"], "reservation.create");
    assert_eq!(command["input"]["source"], "direct");
    assert_eq!(command["input"]["guestId"], "g1");
    assert_eq!(command["input"].get("guest"), None);
    assert_eq!(command["input"]["rooms"][0]["typeId"], "deluxe");
    assert_eq!(command["input"]["rooms"][0]["rateId"], "rate1");
    assert_eq!(command["input"]["rooms"][0]["adults"], 2);
    assert_eq!(command["input"]["rooms"][0]["quantity"], 1);
    let mut zero_adults = line.clone();
    zero_adults.adults = 0;
    let mut zero_quantity = line.clone();
    zero_quantity.quantity = 0;
    let mut long_stay = line.clone();
    long_stay.departure = "2028-01-11".to_owned();
    let mut no_type = line.clone();
    no_type.type_id = String::new();
    let guest = ReservationGuestInput {
        name: "Ada".to_owned(),
        email: "ada@example.com".to_owned(),
        phone: "081".to_owned(),
    };
    let bad: Vec<SectionIntent> = vec![
        section_intent(
            "",
            SectionAction::ReservationCreate {
                guest_id: Some("g1".to_owned()),
                guest: Some(guest),
                source: "direct".to_owned(),
                rooms: vec![line.clone()],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate {
                guest_id: Some(String::new()),
                guest: None,
                source: "direct".to_owned(),
                rooms: vec![line.clone()],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate {
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: " ".to_owned(),
                rooms: vec![line.clone()],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate {
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: "direct".to_owned(),
                rooms: Vec::new(),
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate {
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: "direct".to_owned(),
                rooms: vec![zero_adults],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate {
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: "direct".to_owned(),
                rooms: vec![zero_quantity],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate {
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: "direct".to_owned(),
                rooms: vec![long_stay],
            },
        ),
        section_intent(
            "",
            SectionAction::ReservationCreate {
                guest_id: Some("g1".to_owned()),
                guest: None,
                source: "direct".to_owned(),
                rooms: vec![no_type],
            },
        ),
    ];
    for want in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, None, &want),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {want:?}"
        );
    }
}

#[test]
fn build_section_charge_add_bounds_hold() {
    for price in [1, 99_999_999_999] {
        let want = section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: price,
                description: "Minibar".to_owned(),
            },
        );
        let command = build_section_command("prop1", 3, Some(1), &want).expect("charge bounds");
        assert_eq!(command["operation"], "charge.add");
        assert_eq!(command["input"]["price"], price);
    }
    let bad: Vec<SectionIntent> = vec![
        section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: -1,
                description: "Minibar".to_owned(),
            },
        ),
        section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: 100_000_000_000,
                description: "Minibar".to_owned(),
            },
        ),
        section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: 100,
                description: " ".to_owned(),
            },
        ),
        section_intent(
            "ga1",
            SectionAction::ChargeAdd {
                account_id: "ga1".to_owned(),
                price_minor: 100,
                description: "x".repeat(2001),
            },
        ),
    ];
    for want in bad {
        assert!(
            matches!(
                build_section_command("prop1", 3, Some(1), &want),
                Err(PmsError::Invalid(_))
            ),
            "must be invalid: {want:?}"
        );
    }
}

#[test]
fn http_stay_action_move_room_posts_with_stay_version() {
    let detail = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = intent(StayAction::MoveRoom {
        room_id: "r9".to_owned(),
        reason: "guest asked".to_owned(),
    });
    let data = run(port.stay_action(&want)).expect("move room");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    assert!(calls[1].0.contains(r#""operation":"stay.move""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""roomId":"r9""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""reason":"guest asked""#), "{}", calls[1].0);
    assert!(
        calls[1].0.contains(r#""expectedStayVersion":2"#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let bad = intent(StayAction::MoveRoom {
        room_id: String::new(),
        reason: String::new(),
    });
    assert!(matches!(
        run(port.stay_action(&bad)),
        Err(PmsError::Invalid(_))
    ));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_stay_action_preview_checkout_posts_id_only() {
    let detail = detail_body(&format!("[{}]", stay_row("s1", stay_data())), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = intent(StayAction::PreviewCheckout);
    let data = run(port.stay_action(&want)).expect("preview checkout");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=s1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"stay.preview_checkout""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""id":"s1""#), "{}", calls[1].0);
    assert!(!calls[1].0.contains("lateFee"), "{}", calls[1].0);
    assert!(!calls[1].0.contains("expectedStayVersion"), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_task_complete_uses_detail_facts() {
    let detail = detail_body(&format!("[{}]", task_json("t1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "t1",
        SectionAction::TaskComplete {
            task_id: "t1".to_owned(),
            checked: vec!["Bathroom".to_owned()],
            notes: "done".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("task complete");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=t1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"task.complete""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""checked":["Bathroom"]"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""notes":"done""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_task_inspect_assign_use_detail_facts() {
    let detail = detail_body(&format!("[{}]", task_json("t1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "t1",
        SectionAction::TaskInspect {
            task_id: "t1".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("task inspect");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].0.contains(r#""operation":"task.inspect""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""input":{"id":"t1"}"#), "{}", calls[1].0);
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "t1",
        SectionAction::TaskAssign {
            task_id: "t1".to_owned(),
            assignee_id: "u2".to_owned(),
            priority: "urgent".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("task assign");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].0.contains(r#""operation":"task.assign""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""assigneeId":"u2""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""priority":"urgent""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_room_targets_use_detail_facts() {
    let detail = detail_body(&format!("[{}]", room_row("r1", room_data())), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "r1",
        SectionAction::TaskCreate {
            room_id: "r1".to_owned(),
            kind: "departure".to_owned(),
            date: "2026-01-01".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("task create");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=r1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"task.create""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""roomId":"r1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""type":"departure""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""date":"2026-01-01""#), "{}", calls[1].0);
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "r1",
        SectionAction::MaintenanceOpen {
            room_id: "r1".to_owned(),
            from: "2026-01-02".to_owned(),
            to: "2026-01-03".to_owned(),
            reason: "leak".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("maintenance open");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].0.contains(r#""operation":"maintenance.open""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""from":"2026-01-02""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""to":"2026-01-03""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""reason":"leak""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_maintenance_close_uses_block_detail_facts() {
    let block = r#"{"id":"b1","kind":"block","version":2,"updatedAt":100,"data":{"name":"Repair","roomId":"r1","from":"2026-01-01","to":"2026-01-02","kind":"maintenance","state":"active"}}"#;
    let detail = detail_body(&format!("[{block}]"), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "b1",
        SectionAction::MaintenanceClose {
            block_id: "b1".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("maintenance close");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=b1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"maintenance.close""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""input":{"id":"b1"}"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_night_resume_uses_detail_facts() {
    let detail = detail_body(&format!("[{}]", night_json("n1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "n1",
        SectionAction::NightResume {
            night_id: "n1".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("night resume");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=n1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"night.resume""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""input":{"id":"n1"}"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_reservation_cancel_no_show_use_detail_facts() {
    let detail = detail_body(&format!("[{}]", reservation_json("res1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "res1",
        SectionAction::ReservationCancel {
            reservation_id: "res1".to_owned(),
            reason: "guest asked".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("reservation cancel");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=res1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"reservation.cancel""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""fee":0"#), "{}", calls[1].0);
    assert!(
        calls[1].0.contains(r#""expectedReservationVersion":3"#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "res1",
        SectionAction::ReservationNoShow {
            reservation_id: "res1".to_owned(),
            reason: "never arrived".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("reservation no-show");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].0.contains(r#""operation":"reservation.no_show""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""expectedVersion":3"#), "{}", calls[1].0);
    assert!(
        !calls[1].0.contains("expectedReservationVersion"),
        "{}",
        calls[1].0
    );
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_charge_add_uses_account_detail_facts() {
    let detail = detail_body(
        &format!("[{}]", account_row("ga1", r#"{"state":"open"}"#)),
        "[]",
    );
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "ga1",
        SectionAction::ChargeAdd {
            account_id: "ga1".to_owned(),
            price_minor: 25_050,
            description: "Minibar".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("charge add");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=ga1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"charge.add""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""guestAccountId":"ga1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""price":25050"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""description":"Minibar""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_reservation_create_uses_list_facts() {
    let list_body = section_body(
        &format!("[{}]", reservation_json("res1")),
        &meta(r#"["res1"]"#, false),
        r#","permissions":["pms.reservations"],"userId":"u1""#,
    );
    let rec = RouteRec::new(
        vec![("section=reservations".to_owned(), ok(200, &list_body))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "",
        SectionAction::ReservationCreate {
            guest_id: Some("g1".to_owned()),
            guest: None,
            source: "direct".to_owned(),
            rooms: vec![ReservationLineInput {
                type_id: "deluxe".to_owned(),
                rate_id: "rate1".to_owned(),
                arrival: "2026-01-10".to_owned(),
                departure: "2026-01-12".to_owned(),
                adults: 2,
                quantity: 1,
            }],
        },
    );
    let data = run(port.section_action(&want)).expect("reservation create");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=reservations"), "{}", calls[0].1);
    assert!(
        calls[1].0.contains(r#""operation":"reservation.create""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""guestId":"g1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""rateId":"rate1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_section_action_shift_close_review_use_detail_facts() {
    let detail = detail_body(&format!("[{}]", shift_json("sh1")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "sh1",
        SectionAction::ShiftClose {
            shift_id: "sh1".to_owned(),
            counted_minor: 24_900,
            handover: "till counted".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("shift close");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].0.contains(r#""operation":"shift.close""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""counted":24900"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""handover":"till counted""#), "{}", calls[1].0);
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &detail))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    let want = section_intent(
        "sh1",
        SectionAction::ShiftReview {
            shift_id: "sh1".to_owned(),
        },
    );
    let data = run(port.section_action(&want)).expect("shift review");
    assert_eq!(data.get("ok").and_then(|value| value.as_bool()), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms?view=detail&id=sh1"
    );
    assert!(
        calls[1].0.contains(r#""operation":"shift.review""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""input":{"id":"sh1"}"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_write_post_failures_map_statuses() {
    let detail = detail_body(&format!("[{}]", task_json("t1")), "[]");
    let want = section_intent(
        "t1",
        SectionAction::TaskInspect {
            task_id: "t1".to_owned(),
        },
    );
    let cases: Vec<(Reply, PmsError)> = vec![
        (
            ok(
                401,
                r#"{"error":{"code":"PMS_UNAUTHORIZED","message":"denied"}}"#,
            ),
            PmsError::Unauthorized,
        ),
        (
            ok(
                403,
                r#"{"error":{"code":"PMS_UNAUTHORIZED","message":"denied"}}"#,
            ),
            PmsError::Unauthorized,
        ),
        (
            ok(
                404,
                r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"gone"}}"#,
            ),
            PmsError::NotFound,
        ),
        (
            ok(
                409,
                r#"{"error":{"code":"PMS_CONFLICT","message":"stale version"}}"#,
            ),
            PmsError::Invalid("stale version".to_owned()),
        ),
        (
            ok(
                422,
                r#"{"error":{"code":"PMS_INVALID","message":"bad terms"}}"#,
            ),
            PmsError::Invalid("bad terms".to_owned()),
        ),
        (
            ok(
                500,
                r#"{"error":{"code":"PMS_INTERNAL","message":"boom"}}"#,
            ),
            PmsError::Unavailable("boom".to_owned()),
        ),
        (
            Err("socket closed".to_owned()),
            PmsError::Unavailable("socket closed".to_owned()),
        ),
    ];
    for (reply, error) in cases {
        let rec = RouteRec::new(
            vec![("view=detail".to_owned(), ok(200, &detail))],
            reply,
        );
        let port = route_http(rec.clone());
        assert_eq!(run(port.section_action(&want)), Err(error));
        assert_eq!(rec.calls().len(), 2);
    }
    let wrong = detail_body(&format!("[{}]", task_json("t2")), "[]");
    let rec = RouteRec::new(
        vec![("view=detail".to_owned(), ok(200, &wrong))],
        ok(200, r#"{"data":{"ok":true},"context":{}}"#),
    );
    let port = route_http(rec.clone());
    assert_eq!(
        run(port.section_action(&want)),
        Err(PmsError::Unavailable(
            "selected record missing from PMS response".to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn default_port_write_actions_fail_closed() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.stay_action(&intent(StayAction::CheckIn))),
        Err(PmsError::Invalid(
            "stay actions are not supported by this port".to_owned()
        ))
    );
    assert_eq!(
        run(mock.section_action(&section_intent(
            "t1",
            SectionAction::TaskInspect {
                task_id: "t1".to_owned(),
            },
        ))),
        Err(PmsError::Invalid(
            "section actions are not supported by this port".to_owned()
        ))
    );
}

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::{Element, VirtualDom};
use erpx_pms_product_ui::screens::{
    Cashier, GuestAccounts, Guests, Housekeeping, NightAudit, PmsHome, ReservationRecord,
    Reservations, RoomList, RoomRecord, StayList, StayRecord, Today,
};

#[derive(Clone)]
struct RootProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    screen: fn(Arc<dyn PmsPort>, String) -> Element,
}

fn root_screen(props: RootProps) -> Element {
    (props.screen)(props.port, props.slug)
}

#[derive(Clone)]
struct RecordProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    screen: fn(Arc<dyn PmsPort>, String, String) -> Element,
}

fn root_record(props: RecordProps) -> Element {
    (props.screen)(props.port, props.slug, props.id)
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
    dom.rebuild_in_place();
    let mut out = String::new();
    for _ in 0..8 {
        run(dom.wait_for_suspense());
        out.push_str(&mutation_text(&dom.render_immediate_to_vec()));
    }
    out
}

fn screen_text(screen: fn(Arc<dyn PmsPort>, String) -> Element, mock: Mock) -> String {
    let port: Arc<dyn PmsPort> = Arc::new(mock);
    render_text(VirtualDom::new_with_props(
        root_screen,
        RootProps {
            port,
            slug: "acme".to_owned(),
            screen,
        },
    ))
}

fn record_text(
    screen: fn(Arc<dyn PmsPort>, String, String) -> Element,
    mock: Mock,
    id: &str,
) -> String {
    let port: Arc<dyn PmsPort> = Arc::new(mock);
    render_text(VirtualDom::new_with_props(
        root_record,
        RecordProps {
            port,
            slug: "acme".to_owned(),
            id: id.to_owned(),
            screen,
        },
    ))
}

#[test]
fn rendered_pms_home_tiles() {
    let text = screen_text(PmsHome, Mock::sample());
    assert!(text.contains("PMS home"), "home title missing:\n{text}");
    assert!(text.contains("Rooms"), "rooms tile missing:\n{text}");
    assert!(
        text.contains("Front desk stays"),
        "stays tile missing:\n{text}"
    );
    assert!(text.contains("First page"), "ready caption missing:\n{text}");
}

#[test]
fn rendered_room_list_rows() {
    let text = screen_text(RoomList, Mock::sample());
    assert!(text.contains("Rooms"), "rooms title missing:\n{text}");
    assert!(text.contains("101"), "room 101 missing:\n{text}");
    assert!(text.contains("102"), "room 102 missing:\n{text}");
}

#[test]
fn rendered_room_record_detail() {
    let text = record_text(RoomRecord, Mock::sample(), "r1");
    assert!(text.contains("Room"), "room title missing:\n{text}");
    assert!(text.contains("101"), "room number missing:\n{text}");
    assert!(text.contains("deluxe"), "room type missing:\n{text}");
    assert!(text.contains("Cleanliness"), "cleanliness missing:\n{text}");
    assert!(text.contains("Active"), "room status missing:\n{text}");
}

#[test]
fn rendered_stay_list_rows() {
    let text = screen_text(StayList, Mock::sample());
    assert!(
        text.contains("Reservations & front desk"),
        "stay title missing:\n{text}"
    );
    assert!(
        text.contains("2026-01-01 · 2026-01-03"),
        "stay dates missing:\n{text}"
    );
    assert!(text.contains("3,978.00 THB"), "stay total missing:\n{text}");
}

#[test]
fn rendered_stay_record_detail() {
    let text = record_text(StayRecord, Mock::sample(), "s1");
    assert!(text.contains("Stay"), "stay title missing:\n{text}");
    assert!(text.contains("in_house"), "stay state missing:\n{text}");
    assert!(text.contains("Nights"), "nights label missing:\n{text}");
    assert!(text.contains("3,978.00 THB"), "stay total missing:\n{text}");
    assert!(text.contains("View room r1"), "room link missing:\n{text}");
}

#[test]
fn rendered_housekeeping_tasks() {
    let text = screen_text(Housekeeping, Mock::sample());
    assert!(text.contains("Housekeeping"), "title missing:\n{text}");
    assert!(
        text.contains("Room 101 · After check-out"),
        "task row missing:\n{text}"
    );
    assert!(text.contains("Urgent"), "task priority missing:\n{text}");
}

#[test]
fn rendered_night_audit_rows() {
    let text = screen_text(NightAudit, Mock::sample());
    assert!(text.contains("Night audit"), "title missing:\n{text}");
    assert!(text.contains("2025-12-31"), "night date missing:\n{text}");
    assert!(text.contains("Completed"), "night state missing:\n{text}");
}

#[test]
fn rendered_cashier_shifts() {
    let text = screen_text(Cashier, Mock::sample());
    assert!(text.contains("Cashier shifts"), "title missing:\n{text}");
    assert!(text.contains("Morning shift"), "shift row missing:\n{text}");
    assert!(text.contains("125.00 THB"), "shift cash missing:\n{text}");
}

#[test]
fn rendered_today_board() {
    let text = screen_text(Today, Mock::sample());
    assert!(text.contains("Today"), "title missing:\n{text}");
    assert!(
        text.contains("Arrivals waiting"),
        "arrivals tile missing:\n{text}"
    );
    assert!(
        text.contains("Rooms to prepare"),
        "tasks tile missing:\n{text}"
    );
    assert!(
        text.contains("Guests in house"),
        "guests tile missing:\n{text}"
    );
    assert!(text.contains("Occupied"), "room status missing:\n{text}");
    assert!(
        text.contains("No arrivals or departures today."),
        "today work empty missing:\n{text}"
    );
}

#[test]
fn rendered_guest_accounts_rows() {
    let text = screen_text(GuestAccounts, Mock::sample());
    assert!(text.contains("Guest accounts"), "title missing:\n{text}");
    assert!(text.contains("Ada bill"), "account row missing:\n{text}");
    assert!(text.contains("15.00 THB"), "account due missing:\n{text}");
}

#[test]
fn rendered_guests_directory() {
    let text = screen_text(Guests, Mock::sample());
    assert!(text.contains("Guests"), "title missing:\n{text}");
    assert!(text.contains("Ada"), "guest row missing:\n{text}");
    assert!(
        text.contains("1 open request"),
        "open requests missing:\n{text}"
    );
    assert!(text.contains("Thai"), "guest sub missing:\n{text}");
}

#[test]
fn rendered_reservations_rows() {
    let text = screen_text(Reservations, Mock::sample());
    assert!(text.contains("Reservations"), "title missing:\n{text}");
    assert!(text.contains("R-1"), "reservation row missing:\n{text}");
    assert!(text.contains("Confirmed"), "reservation state missing:\n{text}");
}

#[test]
fn rendered_reservation_record_detail() {
    let text = record_text(ReservationRecord, Mock::sample(), "res1");
    assert!(text.contains("Reservation"), "title missing:\n{text}");
    assert!(text.contains("R-1"), "number missing:\n{text}");
    assert!(
        text.contains("101 · in_house"),
        "linked stay missing:\n{text}"
    );
}

#[test]
fn rendered_pms_home_unauthorized() {
    let mut mock = Mock::sample();
    mock.fail = Some(PmsError::Unauthorized);
    let text = screen_text(PmsHome, mock);
    assert!(
        text.contains("your session has expired"),
        "sign-in error missing:\n{text}"
    );
}

#[test]
fn rendered_room_list_empty() {
    let mut mock = Mock::sample();
    mock.rooms.clear();
    let text = screen_text(RoomList, mock);
    assert!(text.contains("No rooms yet"), "empty state missing:\n{text}");
}

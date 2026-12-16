use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_pms_product_ui::port::{
    Fut, HttpPmsPort, PmsError, PmsPort, Room, RoomPage, Stay, StayPage,
};
use erpx_pms_product_ui::screens::{
    Pick, error_line, find_room, find_stay, money, pick_room, pick_stay, retryable, room_rows,
    stay_rows,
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
}

struct Mock {
    rooms: Vec<Room>,
    stays: Vec<Stay>,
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
                room_id: "r1".to_owned(),
                arrival: "2026-01-01".to_owned(),
                departure: "2026-01-03".to_owned(),
                adults: 2,
                total_minor: 397_800,
                currency: "THB".to_owned(),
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
fn http_get_room_parse_selected() {
    let rec = Rec::new(
        200,
        r##"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"r1","kind":"room","version":1,"updatedAt":100,"data":{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean","dnd":false}}],"listMeta":{"section":"rooms","kind":"room","ids":["r1"],"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":false,"selectedId":"r1"}},"defaultDate":"2026-01-01"},"context":{}}"##,
    );
    let port = http(rec.clone());
    let got = run(port.get_room("r1")).expect("room");
    let room = got.expect("some room");
    assert_eq!(room.number, "101");
    assert_eq!(room.cleanliness, "clean");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/rooms?selectedId=r1"
    );
}

#[test]
fn http_get_stay_parse_selected() {
    let rec = Rec::new(
        200,
        r##"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"s1","kind":"stay","version":2,"updatedAt":200,"data":{"reservationId":"res1","guestId":"g1","typeId":"deluxe","rateId":"rate1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"state":"in_house","guestAccountId":"ga1","prices":[{"date":"2026-01-01","net":170000,"service":17000,"tax":11900,"total":198900}],"segments":[]}}],"listMeta":{"section":"front-desk","kind":"stay","ids":[],"from":"2025-12-02","to":"2026-03-02","page":0,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":false,"selectedId":"s1"}},"defaultDate":"2026-01-01"},"context":{}}"##,
    );
    let port = http(rec.clone());
    let got = run(port.get_stay("s1")).expect("stay");
    let stay = got.expect("some stay");
    assert_eq!(stay.total_minor, 198_900);
    assert_eq!(stay.currency, "THB");
    assert_eq!(stay.guest_id, "g1");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pms/front-desk?selectedId=s1"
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
        run(port.get_stay("s9")).expect_err("read must fail"),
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
fn http_get_room_absent_and_selected_rules() {
    let body = board(
        &format!("[{}]", room_row("r1", room_data())),
        &meta(r#"["r1"]"#, false),
    );
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_room("r9")).expect("read"), None);
    let selected = board(
        &format!("[{}]", room_row("r1", room_data())),
        r#"{"section":"rooms","kind":"room","ids":["r1"],"page":0,"hasNext":false,"selectedId":"r9"}"#,
    );
    let port = http(Rec::new(200, &selected));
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
    let bad = board(
        &format!(
            "[{}]",
            room_row(
                "r1",
                r#"{"typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean"}"#
            )
        ),
        &meta(r#"["r1"]"#, false),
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
fn http_get_stay_absent_is_none() {
    let body = board(
        &format!("[{}]", stay_row("s1", stay_data())),
        &meta(r#"["s1"]"#, false),
    );
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_stay("s9")).expect("read"), None);
    let found = run(port.get_stay("s1")).expect("read").expect("stay");
    assert_eq!(found.total_minor, 117);
    assert_eq!(found.currency, "THB");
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

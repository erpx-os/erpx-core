use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::wire::command_key;
use erpx_client::{Context, Transport, TransportResponse};
use erpx_pos_product_ui::port::{
    Fut, HttpPosPort, KitchenItem, KitchenPage, Line, Pay, PosError, PosPort, Refund, Sale,
    SalePage, Shift, ShiftPage, Ticket,
};
use erpx_pos_product_ui::screens::{
    blockers, due_minor, error_line, history_rows, history_sale_id, kitchen_action,
    kitchen_adv_landed, kitchen_can_act, kitchen_can_cancel, kitchen_cancel_landed,
    kitchen_done_text, kitchen_items, kitchen_reason_ok, kitchen_state_label, kitchen_stations,
    line_editable, lookup_ready, lookup_sale_id, money, option_summary, refund_review_done_text,
    refund_review_landed, refund_reviewable, retryable, return_reason_ok, sale_rows, shift_rows,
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
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by reads".to_owned())
    }
}

#[derive(Clone)]
struct Routed {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    routes: Arc<Vec<(String, Result<(u16, String), String>)>>,
}

impl Routed {
    fn new(routes: Vec<(&str, Result<(u16, &str), &str>)>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            routes: Arc::new(
                routes
                    .into_iter()
                    .map(|(needle, reply)| {
                        (
                            needle.to_owned(),
                            reply
                                .map(|(status, body)| (status, body.to_owned()))
                                .map_err(str::to_owned),
                        )
                    })
                    .collect(),
            ),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Routed {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        let Some((_, reply)) = self
            .routes
            .iter()
            .find(|(needle, _)| url.contains(needle.as_str()))
        else {
            return Err("no route".to_owned());
        };
        match reply {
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
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by reads".to_owned())
    }
}

fn routed_port(
    routes: Vec<(&str, Result<(u16, &str), &str>)>,
) -> (HttpPosPort<Routed>, Routed) {
    let routed = Routed::new(routes);
    let port = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        routed.clone(),
    )
    .with_context(ctx());
    (port, routed)
}

struct Mock {
    sales: Vec<Sale>,
    shifts: Vec<Shift>,
    fail: Option<PosError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            sales: vec![
                Sale {
                    id: "s1".to_owned(),
                    number: "S-1".to_owned(),
                    state: "completed".to_owned(),
                    total_minor: 12_345,
                    currency: "THB".to_owned(),
                    business_date: "2026-12-16".to_owned(),
                },
                Sale {
                    id: "s2".to_owned(),
                    number: "S-2".to_owned(),
                    state: "open".to_owned(),
                    total_minor: 5_000,
                    currency: "THB".to_owned(),
                    business_date: "2026-12-16".to_owned(),
                },
            ],
            shifts: vec![Shift {
                id: "sh1".to_owned(),
                register_name: "Counter 1".to_owned(),
                business_date: "2026-12-16".to_owned(),
                state: "open".to_owned(),
                opening_minor: 10_000,
                expected_minor: None,
                variance_minor: None,
            }],
            fail: None,
        }
    }
}

impl PosPort for Mock {
    fn list_sales<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, SalePage> {
        let page = SalePage {
            items: self.sales.clone(),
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

    fn get_sale<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Sale>> {
        let found = self.sales.iter().find(|sale| sale.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_shifts<'a>(&'a self) -> Fut<'a, ShiftPage> {
        let page = ShiftPage {
            items: self.shifts.clone(),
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
fn mock_sale_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_sales(None)).expect("sale page");
    let rows = sale_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "S-1");
    assert_eq!(rows[0].sub, "2026-12-16 · completed");
    assert_eq!(rows[0].amount, "123.45 THB");
    let found = run(mock.get_sale("s2")).expect("sale read");
    assert_eq!(found.map(|sale| sale.number), Some("S-2".to_owned()));
    let absent = run(mock.get_sale("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert_eq!(lookup_sale_id(&page, "s2"), Some("s2".to_owned()));
    assert_eq!(lookup_sale_id(&page, "S-1"), Some("s1".to_owned()));
    assert_eq!(lookup_sale_id(&page, "gone"), None);
}

#[test]
fn mock_shift_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_shifts()).expect("shift page");
    let rows = shift_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Counter 1");
    assert_eq!(rows[0].sub, "2026-12-16 · open");
    assert_eq!(rows[0].amount, "100.00");
    let found = run(mock.get_shift("sh1")).expect("shift read");
    assert_eq!(
        found.map(|shift| shift.register_name),
        Some("Counter 1".to_owned())
    );
}

#[test]
fn empty_pages_have_no_rows() {
    let sales = SalePage {
        items: Vec::new(),
        next_cursor: None,
    };
    let shifts = ShiftPage {
        items: Vec::new(),
        next_cursor: None,
    };
    assert!(sale_rows(&sales).is_empty());
    assert!(shift_rows(&shifts).is_empty());
    assert_eq!(lookup_sale_id(&sales, "x"), None);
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
    assert!(error_line(&PosError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&PosError::Unauthorized));
    assert!(
        error_line(&PosError::Forbidden).contains("permission")
    );
    assert!(!error_line(&PosError::Forbidden).contains("Sign-in"));
    assert!(retryable(&PosError::Forbidden));
    assert_eq!(
        error_line(&PosError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&PosError::NotFound));
    assert_eq!(
        error_line(&PosError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&PosError::Unavailable("down".to_owned())));
    assert!(!retryable(&PosError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(PosError::Unavailable("down".to_owned()));
    let err = run(mock.list_sales(None)).expect_err("page must fail");
    assert_eq!(err, PosError::Unavailable("down".to_owned()));
}

#[derive(Clone)]
struct CmdRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<Result<(u16, String), String>>,
}

impl CmdRec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for CmdRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("get is not used by commands".to_owned())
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
            format!("PATCH {body}"),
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
}

fn cmd_http(transport: CmdRec) -> HttpPosPort<CmdRec> {
    HttpPosPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpPosPort<Rec> {
    HttpPosPort::new(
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
fn http_list_sales_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"sales":[],"salesPage":{"items":[],"previousCursor":null,"nextCursor":null,"hasMore":false}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_sales(Some("cur/1"))).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?tab=history&cursor=cur%2F1"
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
fn http_list_sales_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"sales":[{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16"}],"salesPage":{"items":[{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16"}],"previousCursor":null,"nextCursor":"cur2","hasMore":true}},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_sales(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(page.items.len(), 1);
    let sale = &page.items[0];
    assert_eq!(sale.id, "s1");
    assert_eq!(sale.number, "S-1");
    assert_eq!(sale.state, "completed");
    assert_eq!(sale.total_minor, 12_345);
    assert_eq!(sale.currency, "THB");
    assert_eq!(sale.business_date, "2026-12-16");
}

#[test]
fn http_get_sale_parse_workspace() {
    let rec = Rec::new(
        200,
        r#"{"data":{"sale":{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16"},"lines":[],"payments":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_sale("s1")).expect("sale");
    let sale = got.expect("some sale");
    assert_eq!(sale.number, "S-1");
    assert_eq!(sale.total_minor, 12_345);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?sale=s1"
    );
}

#[test]
fn http_list_shifts_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000,"expected_minor":null,"variance_minor":null,"cash_expected_minor":10000}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_shifts()).expect("page");
    assert_eq!(page.next_cursor, None);
    assert_eq!(page.items.len(), 1);
    let shift = &page.items[0];
    assert_eq!(shift.register_name, "Counter 1");
    assert_eq!(shift.opening_minor, 10_000);
    assert_eq!(shift.expected_minor, None);
    assert_eq!(shift.variance_minor, None);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?tab=shifts"
    );
}

#[test]
fn http_get_shift_by_id_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"closed","opening_minor":10000,"expected_minor":null,"variance_minor":null}],"cashMovements":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_shift("sh1")).expect("shift");
    let shift = got.expect("some shift");
    assert_eq!(shift.register_name, "Counter 1");
    assert_eq!(shift.state, "closed");
    assert_eq!(shift.opening_minor, 10_000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?tab=shifts&shift=sh1"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"shifts":[{"id":"sh/1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    run(port.get_shift("sh/1")).expect("shift");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?tab=shifts&shift=sh%2F1"
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_shift("")).expect_err("empty id must fail"),
        PosError::Invalid("shift id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_get_shift_malformed_success_is_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"shifts":[{"id":"sh2","register_name":"Counter 2","business_date":"2026-12-16","state":"open","opening_minor":10000}]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("mismatched shift must fail"),
        PosError::Unavailable("missing shift".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"shifts":[]},"context":{}}"#));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("empty by-id rows must fail"),
        PosError::Unavailable("missing shift".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000},{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000}]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("duplicate shifts must fail"),
        PosError::Unavailable("duplicate shift".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{},"context":{}}"#));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("missing shifts must fail"),
        PosError::Unavailable("missing shifts list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"shifts":[{"register_name":"Counter 1"}]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("id-less shift must fail"),
        PosError::Unavailable("malformed shift row".to_owned())
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_sales(None)).expect_err("must be unauthorized");
    assert_eq!(err, PosError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_sale("s1")).expect_err("must be forbidden");
    assert_eq!(err, PosError::Forbidden);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"POS_NOT_FOUND","message":"The selected sale is outside this workspace."}}"#,
    ));
    assert_eq!(run(port.get_sale("s9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_shifts()).expect_err("list 404 must fail");
    assert_eq!(err, PosError::NotFound);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"POS_NOT_FOUND","message":"Record not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_shift("sh9")).expect("read"), None);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_shifts()).expect_err("must be unavailable");
    assert_eq!(
        err,
        PosError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"POS_READ_UNAVAILABLE","message":"The workspace read is unavailable."}}"#,
    ));
    let err = run(port.list_sales(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        PosError::Unavailable("The workspace read is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpPosPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_sales(None)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        PosError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_sale("")).expect_err("empty id must fail");
    assert_eq!(err, PosError::Invalid("sale id is required".to_owned()));
    let err = run(port.get_shift("")).expect_err("empty id must fail");
    assert_eq!(err, PosError::Invalid("shift id is required".to_owned()));
}

#[test]
fn http_port_emits_stamp_when_context_carries_it() {
    let rec = Rec::new(
        200,
        r#"{"data":{"sales":[],"salesPage":{"items":[],"nextCursor":null}},"context":{}}"#,
    );
    let context = ctx()
        .with_module("pos")
        .with_destination("pos")
        .with_proof("__Host-erpx-product=proof-1");
    let port = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(context);
    run(port.list_sales(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-module"), Some("pos"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-destination"),
        Some("pos")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-proof"),
        Some("__Host-erpx-product=proof-1")
    );
}

#[test]
fn http_port_omits_stamp_when_context_has_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"sales":[],"salesPage":{"items":[],"nextCursor":null}},"context":{}}"#,
    );
    let port = http(rec.clone());
    run(port.list_sales(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-module"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-destination"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-proof"), None);
}

#[test]
fn http_get_sale_malformed_success_is_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"sale":null,"lines":[],"payments":[]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_sale("s1")).expect_err("null sale must fail"),
        PosError::Unavailable("malformed sale".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"lines":[]},"context":{}}"#));
    assert_eq!(
        run(port.get_sale("s1")).expect_err("missing sale must fail"),
        PosError::Unavailable("missing sale".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"sale":{"id":"s2","number":"S-2","state":"open","total_minor":5000,"currency":"THB","business_date":"2026-12-16"}},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_sale("s1")).expect_err("mismatched sale must fail"),
        PosError::Unavailable("sale id mismatch".to_owned())
    );
}

#[test]
fn http_lists_missing_rows_are_unavailable() {
    let port = http(Rec::new(200, r#"{"data":{},"context":{}}"#));
    assert_eq!(
        run(port.list_sales(None)).expect_err("missing sales must fail"),
        PosError::Unavailable("missing sales list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"sales":[],"salesPage":{"nextCursor":null}},"context":{}}"#,
    ));
    assert_eq!(
        run(port.list_sales(None)).expect_err("missing page items must fail"),
        PosError::Unavailable("missing sales list".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{},"context":{}}"#));
    assert_eq!(
        run(port.list_shifts()).expect_err("missing shifts must fail"),
        PosError::Unavailable("missing shifts list".to_owned())
    );
}

#[test]
fn http_lists_malformed_row_is_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"sales":[{"number":"S-1"}],"salesPage":{"items":[{"number":"S-1"}],"nextCursor":null}},"context":{}}"#,
    ));
    assert_eq!(
        run(port.list_sales(None)).expect_err("id-less sale must fail"),
        PosError::Unavailable("malformed sale row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"shifts":[{"register_name":"Counter 1"}]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.list_shifts()).expect_err("id-less shift must fail"),
        PosError::Unavailable("malformed shift row".to_owned())
    );
}

#[test]
fn http_record_reads_propagate_transport_and_denied() {
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_sale("s1")).expect_err("transport must fail"),
        PosError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("transport must fail"),
        PosError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("denied must fail"),
        PosError::Forbidden
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_shifts()).expect_err("denied list must fail"),
        PosError::Forbidden
    );
}

#[test]
fn mock_default_ticket_and_search_fail_closed() {
    let mock = Mock::sample();
    let sale = run(mock.get_sale("s1")).expect("sale read");
    assert_eq!(sale.map(|sale| sale.id), Some("s1".to_owned()));
    assert_eq!(
        run(mock.get_ticket("s1")).expect_err("fabricated ticket must fail"),
        PosError::Unavailable("Ticket detail read is unavailable in this port.".to_owned())
    );
    assert_eq!(
        run(mock.search_sales("S-1")).expect_err("bounded search must fail"),
        PosError::Unavailable("Receipt search is unavailable in this port.".to_owned())
    );
}

#[test]
fn lookup_sale_id_requires_exact_match() {
    let page = SalePage {
        items: vec![
            Sale {
                id: "s1".to_owned(),
                number: "S-1".to_owned(),
                state: "open".to_owned(),
                total_minor: 100,
                currency: "THB".to_owned(),
                business_date: "2026-12-16".to_owned(),
            },
            Sale {
                id: "s2".to_owned(),
                number: "S-10".to_owned(),
                state: "open".to_owned(),
                total_minor: 200,
                currency: "THB".to_owned(),
                business_date: "2026-12-16".to_owned(),
            },
        ],
        next_cursor: None,
    };
    assert_eq!(lookup_sale_id(&page, "s2"), Some("s2".to_owned()));
    assert_eq!(lookup_sale_id(&page, "s-10"), Some("s2".to_owned()));
    assert_eq!(lookup_sale_id(&page, " S-1 "), Some("s1".to_owned()));
    assert_eq!(lookup_sale_id(&page, "S-"), None);
    assert_eq!(lookup_sale_id(&page, ""), None);
    assert_eq!(lookup_sale_id(&page, "gone"), None);
    let subset = SalePage {
        items: vec![page.items[1].clone()],
        next_cursor: None,
    };
    assert_eq!(lookup_sale_id(&subset, "S-1"), None);
}

const TICKET_WORKSPACE: &str = r#"{"data":{"sale":{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16","version":3},"lines":[{"id":"l1","fulfillment_state":"delivered","name":"Rice","quantity_milli":2000,"returned_milli":0,"price_minor":5000,"discount_minor":0,"subtotal_minor":10000}],"payments":[{"state":"succeeded","method":"cash","amount_minor":12345}],"shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000}],"permissions":{"pos.sell":true,"pos.approve":true}},"context":{}}"#;

const TICKET_REFUNDS: &str = r#"{"data":{"refunds":[{"id":"r1","sale_id":"s1","state":"requested","amount_minor":1000,"currency":"THB","reason":"Cold food","created_at":1766000000000,"version":1,"lines_json":"[{\"lineId\":\"l1\",\"quantityMilli\":1000,\"restock\":true}]"}]},"context":{}}"#;

#[test]
fn http_get_ticket_by_id_and_refunds() {
    let (port, routed) = routed_port(vec![
        ("/pos/workspace?sale=s1", Ok((200, TICKET_WORKSPACE))),
        ("/pos/front-workspace?sale=s1", Ok((200, TICKET_REFUNDS))),
    ]);
    let ticket = run(port.get_ticket("s1"))
        .expect("ticket")
        .expect("some ticket");
    assert_eq!(ticket.sale.id, "s1");
    assert_eq!(ticket.sale.number, "S-1");
    assert_eq!(ticket.version, 3);
    assert!(ticket.can_sell);
    assert!(ticket.can_approve);
    assert_eq!(ticket.lines.len(), 1);
    assert_eq!(ticket.lines[0].name, "Rice");
    assert_eq!(ticket.lines[0].quantity_milli, 2000);
    assert_eq!(ticket.payments.len(), 1);
    assert_eq!(ticket.payments[0].method, "cash");
    assert_eq!(ticket.shifts.len(), 1);
    assert!(ticket.refunds_known);
    assert_eq!(ticket.refunds.len(), 1);
    assert_eq!(ticket.refunds[0].sale_id, "s1");
    assert_eq!(ticket.refunds[0].lines, vec![("l1".to_owned(), 1000, true)]);
    let calls = routed.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?sale=s1"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/front-workspace?sale=s1"
    );
    let (port, routed) = routed_port(vec![
        (
            "/pos/workspace?sale=s%2F1",
            Ok((
                200,
                r#"{"data":{"sale":{"id":"s/1","number":"S-1","state":"open","total_minor":100,"currency":"THB","business_date":"2026-12-16","version":1},"lines":[],"payments":[],"shifts":[],"permissions":{}},"context":{}}"#,
            )),
        ),
        (
            "/pos/front-workspace?sale=s%2F1",
            Ok((200, r#"{"data":{"refunds":[]},"context":{}}"#)),
        ),
    ]);
    let ticket = run(port.get_ticket("s/1"))
        .expect("ticket")
        .expect("some ticket");
    assert_eq!(ticket.sale.id, "s/1");
    assert!(!ticket.can_approve);
    let calls = routed.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?sale=s%2F1"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/front-workspace?sale=s%2F1"
    );
}

#[test]
fn http_get_ticket_refunds_failure_stays_unknown() {
    let (port, routed) = routed_port(vec![
        ("/pos/workspace?sale=s1", Ok((200, TICKET_WORKSPACE))),
        ("/pos/front-workspace?sale=s1", Err("connection refused")),
    ]);
    let ticket = run(port.get_ticket("s1"))
        .expect("ticket")
        .expect("some ticket");
    assert!(ticket.refunds.is_empty());
    assert!(!ticket.refunds_known);
    assert_eq!(routed.calls().len(), 2);
    let (port, routed) = routed_port(vec![
        ("/pos/workspace?sale=s1", Ok((200, TICKET_WORKSPACE))),
        (
            "/pos/front-workspace?sale=s1",
            Ok((
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
            )),
        ),
    ]);
    let ticket = run(port.get_ticket("s1"))
        .expect("ticket")
        .expect("some ticket");
    assert!(ticket.refunds.is_empty());
    assert!(!ticket.refunds_known);
    assert_eq!(routed.calls().len(), 2);
}

#[test]
fn http_get_ticket_not_found_denied_transport_and_empty() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"POS_NOT_FOUND","message":"The selected sale is outside this workspace."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(run(port.get_ticket("s9")).expect("read"), None);
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_ticket("s1")).expect_err("denied must fail"),
        PosError::Forbidden
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_ticket("s1")).expect_err("transport must fail"),
        PosError::Unavailable("connection refused".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_ticket("")).expect_err("empty id must fail"),
        PosError::Invalid("sale id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(
        200,
        r#"{"data":{"sale":{"id":"s2","number":"S-2","state":"open","total_minor":5000,"currency":"THB","business_date":"2026-12-16","version":1},"lines":[],"payments":[],"shifts":[],"permissions":{}},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_ticket("s1")).expect_err("mismatched sale must fail"),
        PosError::Unavailable("sale id mismatch".to_owned())
    );
}

#[test]
fn http_get_shift_list_response_is_not_a_detail() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000},{"id":"sh2","register_name":"Counter 2","business_date":"2026-12-16","state":"open","opening_minor":10000}]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("list response must fail"),
        PosError::Unavailable("duplicate shift".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"shifts":[{"id":"sh2","register_name":"Counter 2","business_date":"2026-12-16","state":"open","opening_minor":10000},{"id":"sh3","register_name":"Counter 3","business_date":"2026-12-16","state":"open","opening_minor":10000}]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("list response must fail"),
        PosError::Unavailable("duplicate shift".to_owned())
    );
}

#[test]
fn http_search_sales_server_query_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"sales":[],"salesPage":{"items":[{"id":"s1","number":"S-1","state":"open","total_minor":100,"currency":"THB","business_date":"2026-12-16"}],"previousCursor":null,"nextCursor":null,"hasMore":false}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.search_sales("S/1 x")).expect("page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].number, "S-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?tab=history&q=S%2F1%20x"
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.search_sales("  ")).expect_err("empty query must fail"),
        PosError::Invalid("Enter a receipt number to look up.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let long = "x".repeat(101);
    assert_eq!(
        run(port.search_sales(&long)).expect_err("long query must fail"),
        PosError::Invalid("Review the receipt number.".into())
    );
    assert!(rec.calls().is_empty());
}

fn make_ticket(state: &str, fulfillment: &str, can_sell: bool, version: i64) -> (Ticket, Line) {
    let line = Line {
        id: "l1".to_owned(),
        fulfillment_state: fulfillment.to_owned(),
        name: "Rice".to_owned(),
        quantity_milli: 2000,
        returned_milli: 0,
        price_minor: 5000,
        discount_minor: 0,
        subtotal_minor: 10000,
    };
    let ticket = Ticket {
        sale: Sale {
            id: "s1".to_owned(),
            number: "S-1".to_owned(),
            state: state.to_owned(),
            total_minor: 10000,
            currency: "THB".to_owned(),
            business_date: "2026-12-16".to_owned(),
        },
        lines: vec![line.clone()],
        payments: Vec::new(),
        shifts: Vec::new(),
        version,
        can_sell,
        can_approve: false,
        refunds: Vec::new(),
        refunds_known: true,
    };
    (ticket, line)
}

#[test]
fn line_editable_matches_server_states() {
    let (ticket, line) = make_ticket("open", "draft", true, 1);
    assert!(line_editable(&ticket, &line));
    let (ticket, line) = make_ticket("held", "draft", true, 1);
    assert!(line_editable(&ticket, &line));
    let (ticket, line) = make_ticket("completed", "draft", true, 1);
    assert!(!line_editable(&ticket, &line));
    let (ticket, line) = make_ticket("payment_pending", "draft", true, 1);
    assert!(!line_editable(&ticket, &line));
    let (ticket, line) = make_ticket("open", "delivered", true, 1);
    assert!(!line_editable(&ticket, &line));
    let (ticket, line) = make_ticket("open", "draft", false, 1);
    assert!(!line_editable(&ticket, &line));
    let (ticket, line) = make_ticket("open", "draft", true, 0);
    assert!(!line_editable(&ticket, &line));
}

#[test]
fn lookup_ready_bounds_match_port() {
    assert!(!lookup_ready(""));
    assert!(!lookup_ready("   "));
    assert!(lookup_ready("S-1"));
    assert!(lookup_ready(&"x".repeat(100)));
    assert!(!lookup_ready(&"x".repeat(101)));
}

#[test]
fn return_reason_ok_bounds_match_port() {
    assert!(!return_reason_ok(""));
    assert!(!return_reason_ok("ab"));
    assert!(!return_reason_ok("  ab  "));
    assert!(return_reason_ok("abc"));
    assert!(return_reason_ok(&"x".repeat(1000)));
    assert!(!return_reason_ok(&"x".repeat(1001)));
}

#[test]
fn css_uses_horizon_pulse_tokens() {
    let css = include_str!("../src/pos.css");
    for token in [
        "--ui-font-sans",
        "--ui-ink-strong",
        "--ui-muted",
        "--ui-card",
        "--ui-line",
        "--ui-line-strong",
        "--ui-brand",
        "--ui-brand-soft",
        "--ui-on-brand",
        "--ui-red",
        "--ui-green",
        "--ui-amber",
        "--ui-focus-ring-color",
        "--ui-radius-lg",
        "--ui-radius-md",
        "--ui-control-height",
        "--ui-motion-fast",
        "--ui-ease-standard",
    ] {
        assert!(css.contains(token), "missing token {token}");
    }
    for hex in [
        "#17202b",
        "#62748a",
        "#d8e0ea",
        "#e6ecf2",
        "#eef4fc",
        "#1d5fb8",
        "#b9cbdf",
        "#b3261e",
        "#137333",
        "#8a5a00",
        "#2f69f5",
    ] {
        assert!(!css.contains(&format!(":{hex}")), "bare hex {hex} after colon");
        assert!(!css.contains(&format!(" {hex}")), "bare hex {hex} after space");
    }
}

#[test]
fn css_keyboard_focus_and_reduced_motion_hold() {
    let css = include_str!("../src/pos.css");
    assert!(css.contains(".pos-root button:focus-visible"));
    assert!(css.contains(".pos-root input:focus-visible"));
    assert!(css.contains("@media (prefers-reduced-motion:reduce)"));
    assert!(css.contains("transition:none!important"));
    assert!(css.contains("animation:none!important"));
}

#[test]
fn http_get_ticket_parses_refunded_minor() {
    let (port, _routed) = routed_port(vec![
        (
            "/pos/workspace?sale=s1",
            Ok((
                200,
                r#"{"data":{"sale":{"id":"s1","number":"S-1","state":"payment_pending","total_minor":10000,"currency":"THB","business_date":"2026-12-16","version":4},"lines":[],"payments":[{"state":"succeeded","method":"cash","amount_minor":10000,"refunded_minor":2500}],"shifts":[],"permissions":{"pos.sell":true}},"context":{}}"#,
            )),
        ),
        ("/pos/front-workspace?sale=s1", Ok((200, r#"{"data":{"refunds":[]},"context":{}}"#))),
    ]);
    let ticket = run(port.get_ticket("s1"))
        .expect("ticket")
        .expect("some ticket");
    assert_eq!(ticket.payments.len(), 1);
    assert_eq!(ticket.payments[0].refunded_minor, 2500);
    assert_eq!(due_minor(&ticket), 2500);
}

#[test]
fn refunded_payment_reduces_paid_and_due() {
    let (mut ticket, _line) = make_ticket("payment_pending", "delivered", true, 2);
    ticket.payments = vec![Pay {
        state: "succeeded".to_owned(),
        method: "cash".to_owned(),
        amount_minor: 10000,
        refunded_minor: 2500,
    }];
    assert_eq!(due_minor(&ticket), 2500);
    assert!(blockers(&ticket, false).contains(&"Payment is incomplete."));
    ticket.payments[0].refunded_minor = 0;
    assert_eq!(due_minor(&ticket), 0);
    assert!(!blockers(&ticket, false).contains(&"Payment is incomplete."));
}

#[test]
fn http_set_line_qty_discount_bound_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.set_line_qty("s1", 2, "l1", 2000, 100_000_000_000))
            .expect_err("oversized discount must fail"),
        PosError::Invalid("Review the line discount.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn screens_source_has_no_mock_rows() {
    let src = include_str!("../src/screens.rs");
    let port = include_str!("../src/port.rs");
    for banned in ["Mock::", "sample()", "S-1", "Counter 1"] {
        assert!(!src.contains(banned), "screens.rs contains {banned}");
        assert!(!port.contains(banned), "port.rs contains {banned}");
    }
}

fn make_kitchen(state: &str, version: i64) -> KitchenItem {
    KitchenItem {
        id: "k1".to_owned(),
        state: state.to_owned(),
        station: "Grill".to_owned(),
        product_name: "Rice".to_owned(),
        sale_numbers: "S-1".to_owned(),
        note: String::new(),
        modifiers_json: "[]".to_owned(),
        quantity_milli: 2000,
        business_date: "2026-12-16".to_owned(),
        version,
    }
}

fn make_kitchen_page(item: KitchenItem) -> KitchenPage {
    KitchenPage {
        items: vec![item],
        can_sell: true,
        can_kitchen: true,
        can_approve: true,
    }
}

#[test]
fn http_list_kitchen_request_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"kitchen":[{"id":"k1","state":"queued","station":"Grill","product_name":"Rice","sale_numbers":"S-1, S-2","note":"Less spicy","modifiers_json":"[]","quantity_milli":2000,"business_date":"2026-12-16","version":2},{"id":"k2","state":"draft","product_id":"p9","quantity_milli":1000,"version":1}],"permissions":{"pos.sell":true,"pos.kitchen":true,"pos.approve":false}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_kitchen()).expect("kitchen page");
    assert_eq!(page.items.len(), 2);
    let first = &page.items[0];
    assert_eq!(first.id, "k1");
    assert_eq!(first.state, "queued");
    assert_eq!(first.station, "Grill");
    assert_eq!(first.product_name, "Rice");
    assert_eq!(first.sale_numbers, "S-1, S-2");
    assert_eq!(first.note, "Less spicy");
    assert_eq!(first.quantity_milli, 2000);
    assert_eq!(first.version, 2);
    assert_eq!(page.items[1].product_name, "p9");
    assert!(page.can_sell);
    assert!(page.can_kitchen);
    assert!(!page.can_approve);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/front-workspace?tab=kitchen"
    );
}

#[test]
fn http_list_kitchen_missing_or_malformed_fails_closed() {
    let port = http(Rec::new(200, r#"{"data":{},"context":{}}"#));
    assert_eq!(
        run(port.list_kitchen()).expect_err("missing kitchen must fail"),
        PosError::Unavailable("missing kitchen list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"kitchen":{}},"context":{}}"#,
    ));
    assert_eq!(
        run(port.list_kitchen()).expect_err("non-list kitchen must fail"),
        PosError::Unavailable("missing kitchen list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"kitchen":[{"state":"queued"}]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.list_kitchen()).expect_err("id-less kitchen row must fail"),
        PosError::Unavailable("malformed kitchen row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"kitchen":[{"id":"k1"}]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.list_kitchen()).expect_err("state-less kitchen row must fail"),
        PosError::Unavailable("malformed kitchen row".to_owned())
    );
}

#[test]
fn http_list_kitchen_denied_and_down() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_kitchen()).expect_err("denied must fail"),
        PosError::Forbidden
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.list_kitchen()).expect_err("transport must fail"),
        PosError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn mock_default_kitchen_port_fails_closed() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.list_kitchen()).expect_err("fabricated queue must fail"),
        PosError::Unavailable("Kitchen queue is unavailable in this port.".to_owned())
    );
    assert_eq!(
        run(mock.transition_kitchen("k1", 1, "queued")).expect_err("fabricated update must fail"),
        PosError::Unavailable(
            "Kitchen updates are not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.cancel_kitchen("k1", 1, "Burnt food")).expect_err("fabricated cancel must fail"),
        PosError::Unavailable(
            "Kitchen cancellation is not available on this connection.".to_owned()
        )
    );
}

#[test]
fn kitchen_helpers_match_legacy_flow() {
    assert_eq!(kitchen_state_label("draft"), "Not sent");
    assert_eq!(kitchen_state_label("queued"), "Kitchen pending");
    assert_eq!(kitchen_state_label("preparing"), "In progress");
    assert_eq!(kitchen_state_label("ready"), "Ready to serve");
    assert_eq!(kitchen_state_label("delivered"), "Delivered");
    assert_eq!(kitchen_state_label("cancelled"), "Cancelled");
    assert_eq!(kitchen_state_label(""), "Unknown status");
    assert_eq!(kitchen_state_label("weird-state"), "weird-state");
    assert_eq!(
        kitchen_action("draft"),
        Some(("Send to kitchen", "queued"))
    );
    assert_eq!(
        kitchen_action("queued"),
        Some(("Start · consume ingredients", "preparing"))
    );
    assert_eq!(
        kitchen_action("preparing"),
        Some(("Ready to serve", "ready"))
    );
    assert_eq!(kitchen_action("ready"), Some(("Delivered", "delivered")));
    assert_eq!(kitchen_action("delivered"), None);
    assert_eq!(kitchen_action("cancelled"), None);
    assert_eq!(kitchen_action(""), None);
    assert_eq!(kitchen_done_text("queued"), "Item sent to the kitchen.");
    assert_eq!(kitchen_done_text("preparing"), "Preparation started.");
    assert_eq!(kitchen_done_text("ready"), "Item ready to serve.");
    assert_eq!(kitchen_done_text("delivered"), "Item delivered.");
    assert_eq!(kitchen_done_text("cancelled"), "Item cancelled.");
    assert_eq!(kitchen_done_text("other"), "Kitchen item updated.");
}

#[test]
fn kitchen_permissions_gate_actions_and_cancel() {
    let page = make_kitchen_page(make_kitchen("queued", 1));
    assert!(kitchen_can_act(&page, &make_kitchen("draft", 1)));
    assert!(kitchen_can_act(&page, &make_kitchen("queued", 1)));
    assert!(kitchen_can_act(&page, &make_kitchen("preparing", 1)));
    assert!(kitchen_can_act(&page, &make_kitchen("ready", 1)));
    assert!(!kitchen_can_act(&page, &make_kitchen("delivered", 1)));
    assert!(!kitchen_can_act(&page, &make_kitchen("queued", 0)));
    let mut sell_only = make_kitchen_page(make_kitchen("queued", 1));
    sell_only.can_kitchen = false;
    sell_only.can_approve = false;
    assert!(kitchen_can_act(&sell_only, &make_kitchen("draft", 1)));
    assert!(kitchen_can_act(&sell_only, &make_kitchen("ready", 1)));
    assert!(!kitchen_can_act(&sell_only, &make_kitchen("queued", 1)));
    assert!(!kitchen_can_act(&sell_only, &make_kitchen("preparing", 1)));
    assert!(!kitchen_can_cancel(&sell_only, &make_kitchen("queued", 1)));
    let mut kitchen_only = make_kitchen_page(make_kitchen("queued", 1));
    kitchen_only.can_sell = false;
    kitchen_only.can_approve = false;
    assert!(kitchen_can_act(&kitchen_only, &make_kitchen("preparing", 1)));
    assert!(!kitchen_can_cancel(&kitchen_only, &make_kitchen("queued", 1)));
    assert!(kitchen_can_cancel(&page, &make_kitchen("draft", 1)));
    assert!(kitchen_can_cancel(&page, &make_kitchen("preparing", 1)));
    assert!(kitchen_can_cancel(&page, &make_kitchen("delivered", 1)));
    assert!(!kitchen_can_cancel(&page, &make_kitchen("cancelled", 1)));
    assert!(!kitchen_can_cancel(&page, &make_kitchen("queued", 0)));
    let mut no_kitchen = make_kitchen_page(make_kitchen("queued", 1));
    no_kitchen.can_kitchen = false;
    assert!(!kitchen_can_cancel(&no_kitchen, &make_kitchen("queued", 1)));
}

#[test]
fn kitchen_reason_station_and_filter_helpers() {
    assert!(!kitchen_reason_ok(""));
    assert!(!kitchen_reason_ok("ab"));
    assert!(!kitchen_reason_ok("  ab  "));
    assert!(kitchen_reason_ok("abc"));
    assert!(kitchen_reason_ok(&"x".repeat(500)));
    assert!(!kitchen_reason_ok(&"x".repeat(501)));
    let mut page = make_kitchen_page(make_kitchen("queued", 1));
    let mut second = make_kitchen("preparing", 1);
    second.id = "k2".to_owned();
    second.station = "Fry".to_owned();
    let mut dup = make_kitchen("ready", 1);
    dup.id = "k3".to_owned();
    let mut blank = make_kitchen("draft", 1);
    blank.id = "k4".to_owned();
    blank.station = "  ".to_owned();
    page.items = vec![page.items[0].clone(), second.clone(), dup, blank];
    assert_eq!(
        kitchen_stations(&page),
        vec!["Grill".to_owned(), "Fry".to_owned()]
    );
    assert_eq!(kitchen_items(&page, None).len(), 4);
    let grill = kitchen_items(&page, Some("Grill"));
    assert_eq!(grill.len(), 2);
    assert_eq!(grill[0].id, "k1");
    assert!(kitchen_items(&page, Some("Bar")).is_empty());
}

#[test]
fn kitchen_landed_helpers() {
    let page = make_kitchen_page(make_kitchen("preparing", 2));
    assert!(kitchen_adv_landed(
        &page,
        &("k1".to_owned(), 1, "queued".to_owned())
    ));
    assert!(!kitchen_adv_landed(
        &page,
        &("k1".to_owned(), 2, "queued".to_owned())
    ));
    assert!(kitchen_adv_landed(
        &page,
        &("gone".to_owned(), 1, "ready".to_owned())
    ));
    assert!(!kitchen_cancel_landed(&page, &("k1".to_owned(), 2)));
    assert!(kitchen_cancel_landed(&page, &("k1".to_owned(), 1)));
    assert!(kitchen_cancel_landed(&page, &("gone".to_owned(), 1)));
}

#[test]
fn option_summary_parses_snapshot() {
    assert_eq!(
        option_summary(
            r#"[{"id":"m1","name":"Extra spicy","priceMinor":0,"quantity":2,"groupName":"Spice"},{"id":"m2","name":"No cilantro","priceMinor":0}]"#
        ),
        "Spice: Extra spicy × 2, No cilantro"
    );
    assert_eq!(option_summary("[]"), "");
    assert_eq!(option_summary("not json"), "");
    assert_eq!(option_summary(r#"[{"id":"m1","name":"X"}]"#), "");
    assert_eq!(
        option_summary(r#"[{"id":"m1","name":"X","priceMinor":0,"quantity":0}]"#),
        ""
    );
    assert_eq!(
        option_summary(r#"[{"id":"m1","name":"Bad\u0001name","priceMinor":0}]"#),
        ""
    );
}

#[test]
fn history_helpers_filter_completed() {
    let page = SalePage {
        items: vec![
            Sale {
                id: "s1".to_owned(),
                number: "S-1".to_owned(),
                state: "completed".to_owned(),
                total_minor: 100,
                currency: "THB".to_owned(),
                business_date: "2026-12-16".to_owned(),
            },
            Sale {
                id: "s2".to_owned(),
                number: "S-2".to_owned(),
                state: "open".to_owned(),
                total_minor: 200,
                currency: "THB".to_owned(),
                business_date: "2026-12-16".to_owned(),
            },
            Sale {
                id: "s3".to_owned(),
                number: "S-10".to_owned(),
                state: "completed".to_owned(),
                total_minor: 300,
                currency: "THB".to_owned(),
                business_date: "2026-12-16".to_owned(),
            },
        ],
        next_cursor: None,
    };
    let rows = history_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "S-1");
    assert_eq!(rows[1].title, "S-10");
    assert_eq!(history_sale_id(&page, "s3"), Some("s3".to_owned()));
    assert_eq!(history_sale_id(&page, "s-10"), Some("s3".to_owned()));
    assert_eq!(history_sale_id(&page, " S-1 "), Some("s1".to_owned()));
    assert_eq!(history_sale_id(&page, "s2"), None);
    assert_eq!(history_sale_id(&page, "S-2"), None);
    assert_eq!(history_sale_id(&page, "S-"), None);
    assert_eq!(history_sale_id(&page, ""), None);
    assert_eq!(history_sale_id(&page, "gone"), None);
}

#[test]
fn http_transition_kitchen_sends_idempotent_command() {
    let body = r#"{"data":{"id":"k1","version":3,"state":"preparing"},"context":{}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    run(port.transition_kitchen("k1", 2, "queued")).expect("transition");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/kitchen.start"
    );
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""id":"k1""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    let key = command_key("pos.kitchen.start", &["k1", "2"]);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let retry_rec = CmdRec::new(200, body);
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port.transition_kitchen("k1", 2, "queued")).expect("retry transition");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    let send_rec = CmdRec::new(
        200,
        r#"{"data":{"id":"k9","version":2,"state":"queued"},"context":{}}"#,
    );
    let send_port = cmd_http(send_rec.clone());
    run(send_port.transition_kitchen("k9", 1, "draft")).expect("send transition");
    let send_calls = send_rec.calls();
    assert_eq!(
        send_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/kitchen.send"
    );
    assert_eq!(
        header(&send_calls[0].2, "idempotency-key"),
        Some(command_key("pos.kitchen.send", &["k9", "1"]).as_str())
    );
}

#[test]
fn http_transition_kitchen_receipt_and_validation_fail_closed() {
    for body in [
        r#"{"data":{"id":"k1","version":3,"state":"ready"},"context":{}}"#,
        r#"{"data":{"id":"k1","version":9,"state":"preparing"},"context":{}}"#,
        r#"{"data":{"id":"k2","version":3,"state":"preparing"},"context":{}}"#,
    ] {
        let port = cmd_http(CmdRec::new(200, body));
        assert_eq!(
            run(port.transition_kitchen("k1", 2, "queued"))
                .expect_err("mismatched receipt must fail"),
            PosError::Unavailable("kitchen receipt mismatch".to_owned())
        );
    }
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.transition_kitchen("k1", 2, "delivered"))
            .expect_err("terminal state must fail locally"),
        PosError::Invalid("Review the kitchen item status.".to_owned())
    );
    assert_eq!(
        run(port.transition_kitchen("", 2, "queued")).expect_err("empty id must fail"),
        PosError::Invalid("kitchen item id is required".to_owned())
    );
    assert_eq!(
        run(port.transition_kitchen("k1", 0, "queued")).expect_err("version must fail"),
        PosError::Invalid("kitchen item version is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_cancel_kitchen_validates_and_sends() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.cancel_kitchen("k1", 2, "ab")).expect_err("short reason must fail locally"),
        PosError::Invalid("Enter a reason between 3 and 500 characters.".to_owned())
    );
    let long = "x".repeat(501);
    assert_eq!(
        run(port.cancel_kitchen("k1", 2, &long)).expect_err("long reason must fail locally"),
        PosError::Invalid("Enter a reason between 3 and 500 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let ok_rec = CmdRec::new(
        200,
        r#"{"data":{"id":"k1","version":3,"state":"cancelled"},"context":{}}"#,
    );
    let ok_port = cmd_http(ok_rec.clone());
    run(ok_port.cancel_kitchen("k1", 2, "  Burnt food  ")).expect("cancel");
    let calls = ok_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/kitchen.cancel"
    );
    assert!(calls[0].0.contains(r#""reason":"Burnt food""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(command_key("pos.kitchen.cancel", &["k1", "2", "Burnt food"]).as_str())
    );
    let bad_port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"k1","version":3,"state":"queued"},"context":{}}"#,
    ));
    assert_eq!(
        run(bad_port.cancel_kitchen("k1", 2, "Burnt food"))
            .expect_err("mismatched cancel receipt must fail"),
        PosError::Unavailable("kitchen receipt mismatch".to_owned())
    );
}

fn make_refund(state: &str, version: i64) -> Refund {
    Refund {
        id: "r1".to_owned(),
        sale_id: "s1".to_owned(),
        state: state.to_owned(),
        amount_minor: 1000,
        currency: "THB".to_owned(),
        reason: "Cold food".to_owned(),
        created_at: 1766000000000,
        version,
        lines: vec![("l1".to_owned(), 1000, true)],
    }
}

#[test]
fn refund_reviewable_requires_approve_role_and_requested_state() {
    let (mut ticket, _) = make_ticket("completed", "delivered", true, 3);
    let refund = make_refund("requested", 1);
    assert!(!refund_reviewable(&ticket, &refund));
    ticket.can_approve = true;
    assert!(refund_reviewable(&ticket, &refund));
    for state in ["approved", "processing", "completed", "rejected", "exception", ""] {
        assert!(!refund_reviewable(&ticket, &make_refund(state, 1)));
    }
    assert!(!refund_reviewable(&ticket, &make_refund("requested", 0)));
    ticket.refunds_known = false;
    assert!(!refund_reviewable(&ticket, &refund));
}

#[test]
fn refund_review_landed_and_done_text() {
    let (mut ticket, _) = make_ticket("completed", "delivered", true, 3);
    ticket.can_approve = true;
    let held = (true, "r1".to_owned(), 1, "Checked the receipt".to_owned());
    ticket.refunds = vec![make_refund("requested", 1)];
    assert!(!refund_review_landed(&ticket, &held));
    ticket.refunds = vec![make_refund("completed", 2)];
    assert!(refund_review_landed(&ticket, &held));
    ticket.refunds = vec![make_refund("rejected", 2)];
    assert!(refund_review_landed(&ticket, &held));
    ticket.refunds = Vec::new();
    assert!(refund_review_landed(&ticket, &held));
    assert_eq!(refund_review_done_text(true), "Refund approved.");
    assert_eq!(refund_review_done_text(false), "Refund rejected.");
}

#[test]
fn mock_port_refund_review_defaults_unavailable() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.approve_refund("r1", 1, "Checked the receipt"))
            .expect_err("approve must fail on the default port"),
        PosError::Unavailable(
            "Refund approval is not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.reject_refund("r1", 1, "Not eligible"))
            .expect_err("reject must fail on the default port"),
        PosError::Unavailable(
            "Refund rejection is not available on this connection.".to_owned()
        )
    );
}

#[test]
fn http_approve_refund_sends_idempotent_command() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":2},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    run(port.approve_refund("r1", 1, "  Checked the receipt  ")).expect("approve");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/refund.approve"
    );
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""id":"r1""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(calls[0].0.contains(r#""reason":"Checked the receipt""#));
    let key = command_key("pos.refund.approve", &["r1", "1", "Checked the receipt"]);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let retry_rec = CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":2},"context":{}}"#,
    );
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port.approve_refund("r1", 1, "Checked the receipt")).expect("retry approve");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_reject_refund_sends_idempotent_command() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1"},"context":{}}"#);
    let port = cmd_http(rec.clone());
    run(port.reject_refund("r1", 1, "  Not eligible  ")).expect("reject");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/refund.reject"
    );
    assert!(calls[0].0.contains(r#""reason":"Not eligible""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(command_key("pos.refund.reject", &["r1", "1", "Not eligible"]).as_str())
    );
}

#[test]
fn http_refund_review_receipt_and_validation_fail_closed() {
    for body in [
        r#"{"data":{"id":"r1","version":9},"context":{}}"#,
        r#"{"data":{"id":"r2","version":2},"context":{}}"#,
        r#"{"data":{"id":"r1"},"context":{}}"#,
    ] {
        let port = cmd_http(CmdRec::new(200, body));
        assert_eq!(
            run(port.approve_refund("r1", 1, "Checked the receipt"))
                .expect_err("mismatched approve receipt must fail"),
            PosError::Unavailable("refund approval receipt mismatch".to_owned())
        );
    }
    for body in [
        r#"{"data":{"id":"r2"},"context":{}}"#,
        r#"{"data":{},"context":{}}"#,
    ] {
        let port = cmd_http(CmdRec::new(200, body));
        assert_eq!(
            run(port.reject_refund("r1", 1, "Not eligible"))
                .expect_err("mismatched reject receipt must fail"),
            PosError::Unavailable("refund rejection receipt mismatch".to_owned())
        );
    }
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.approve_refund("", 1, "Checked the receipt"))
            .expect_err("empty refund id must fail"),
        PosError::Invalid("refund id is required".to_owned())
    );
    assert_eq!(
        run(port.reject_refund("r1", 0, "Not eligible"))
            .expect_err("zero version must fail"),
        PosError::Invalid("refund version is required".to_owned())
    );
    assert_eq!(
        run(port.approve_refund("r1", 1, "  ab  "))
            .expect_err("short reason must fail locally"),
        PosError::Invalid("Enter a reason between 3 and 1000 characters.".to_owned())
    );
    let long = "x".repeat(1001);
    assert_eq!(
        run(port.reject_refund("r1", 1, &long)).expect_err("long reason must fail locally"),
        PosError::Invalid("Enter a reason between 3 and 1000 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}
